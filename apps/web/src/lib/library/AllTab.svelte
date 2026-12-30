<script lang="ts">
  import { getContext } from 'svelte';
  import { lib, LIBRARY_PLAYER, type LibraryPlayer } from './store.svelte';
  import HighlightText from './HighlightText.svelte';
  import LibraryOptions from './LibraryOptions.svelte';
  import PixelCover from '../PixelCover.svelte';
  import Select from '../Select.svelte';
  import {
    getPlaylistTracks,
    getArtistAlbums,
    getArtistTracks,
    getAlbumTracks,
    getSyncSchedules,
    createSyncSchedule,
    deleteSyncSchedule,
    type SyncScheduleDto,
  } from '../api';
  import { openContextMenu, type ContextMenuItem } from '../contextMenu.svelte';
  import { infiniteScroll } from '../utils/infiniteScroll';
  import { runNavigation } from '../navigation-motion';
  import { trackCoverSeed } from '../pixel-art';
  import type {
    LibraryArtistDto,
    LibraryAlbumDto,
    LibraryPlaylistDto,
    LibraryTrackDto,
    PlaylistTrackDto,
  } from '../types';

  type HubBranch = 'playlists' | 'artists' | 'albums' | 'tracks';
  type AllSortBy = 'name' | 'date' | 'added' | 'duration' | 'artist' | 'source';
  type AudioFilter = '' | 'lossless' | 'lossy' | 'missing';
  type MetadataFilter = '' | 'enriched' | 'missing';

  const player = getContext<LibraryPlayer | undefined>(LIBRARY_PLAYER);

  // ── Hub, filter & sort state ───────────────────────────────────────────────
  let branch: HubBranch = $state('playlists');
  let query = $state('');
  let sourceFilter = $state('');
  let providerFilter = $state('');
  let audioFilter: AudioFilter = $state('');
  let genreFilter = $state('');
  let metadataFilter: MetadataFilter = $state('');
  let sortBy: AllSortBy = $state('name');
  let sortDir: 'asc' | 'desc' = $state('asc');

  let selectedPlaylist: LibraryPlaylistDto | null = $state(null);
  let selectedArtist: LibraryArtistDto | null = $state(null);
  let selectedAlbum: LibraryAlbumDto | null = $state(null);

  // ── Loaded detail panes ────────────────────────────────────────────────────
  let playlistTracks: PlaylistTrackDto[] = $state([]);
  let playlistTracksLoading = $state(false);
  let playlistTracksError: string | null = $state(null);

  let artistAlbums: LibraryAlbumDto[] = $state([]);
  let artistAlbumsLoading = $state(false);
  let artistTracks: LibraryTrackDto[] = $state([]);
  let artistTracksLoading = $state(false);

  let albumTracks: LibraryTrackDto[] = $state([]);
  let albumTracksLoading = $state(false);

  let loadingPlayId: number | null = $state(null);

  // ── Scheduled sync (for selected playlist) ─────────────────────────────────
  let syncSchedules: SyncScheduleDto[] = $state([]);
  let syncSchedulesLoaded = $state(false);
  let syncToggling = $state(false);

  async function loadSyncSchedules() {
    try {
      syncSchedules = await getSyncSchedules();
    } catch {
      // Non-blocking in master view
    } finally {
      syncSchedulesLoaded = true;
    }
  }

  function findPlaylistSubscription(url: string): SyncScheduleDto | undefined {
    return syncSchedules.find((s) => s.entity_type === 'playlist' && s.url === url);
  }

  async function togglePlaylistSync(url: string, label: string) {
    syncToggling = true;
    try {
      const existing = findPlaylistSubscription(url);
      if (existing) {
        await deleteSyncSchedule(existing.id);
        syncSchedules = syncSchedules.filter((s) => s.id !== existing.id);
      } else {
        const created = await createSyncSchedule({ url, label });
        syncSchedules = [...syncSchedules, created];
      }
    } finally {
      syncToggling = false;
    }
  }

  // ── Helpers ────────────────────────────────────────────────────────────────
  function norm(s: string | null | undefined): string {
    return (s ?? '').toLowerCase();
  }

  function matches(q: string, ...fields: (string | null | undefined)[]): boolean {
    const needle = q.trim().toLowerCase();
    if (!needle) return true;
    return fields.some((f) => norm(f).includes(needle));
  }

  function remoteCover(src: string | null | undefined): string | null {
    return src && /^https?:\/\//.test(src) ? src : null;
  }

  function fmtDuration(secs: number | null | undefined): string {
    if (secs == null) return '—';
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `${m}:${String(s).padStart(2, '0')}`;
  }

  function toLibraryTrack(t: PlaylistTrackDto): LibraryTrackDto {
    return {
      id: t.id,
      title: t.title,
      artists: t.artists,
      album: t.album,
      date: null,
      genre: t.genre,
      cover: t.cover,
      duration: t.duration,
      track_number: null,
      disc_number: null,
      label: null,
      file_path: t.file_path,
      quality: null,
      needs_validation: t.needs_validation,
      references: [],
      rating: null,
    };
  }

  function hoverItem(type: 'track' | 'album' | 'artist', id: number) {
    lib.hoveredItem = { type, id };
  }

  function unhoverItem(type: 'track' | 'album' | 'artist', id: number) {
    if (lib.hoveredItem?.type === type && lib.hoveredItem?.id === id) {
      lib.hoveredItem = null;
    }
  }

  function updateHash(nextHash: string) {
    if (location.hash !== nextHash) {
      history.replaceState(null, '', nextHash);
    }
  }

  function refPlatforms(
    refs: { ref_type: string; platform: string }[] | undefined,
    kind: 'source' | 'provider',
  ): string[] {
    if (!refs) return [];
    const seen = new Set<string>();
    for (const r of refs) {
      if (r.ref_type.toLowerCase() === kind && r.platform) {
        seen.add(r.platform.toLowerCase());
      }
    }
    return [...seen];
  }

  function matchesRef(
    refs: { ref_type: string; platform: string }[] | undefined,
    kind: 'source' | 'provider',
    filterValue: string,
  ): boolean {
    if (!filterValue) return true;
    return refPlatforms(refs, kind).includes(filterValue.toLowerCase());
  }

  function cmpStr(a: string | null | undefined, b: string | null | undefined): number {
    return (a ?? '').localeCompare(b ?? '', undefined, { sensitivity: 'base' });
  }

  const PLATFORM_LABELS: Record<string, string> = {
    spotify: 'Spotify',
    soundcloud: 'SoundCloud',
    youtube: 'YouTube',
    youtubemusic: 'YouTube Music',
    youtube_music: 'YouTube Music',
    musicbrainz: 'MusicBrainz',
    deezer: 'Deezer',
    tidal: 'Tidal',
    apple: 'Apple Music',
    applemusic: 'Apple Music',
    apple_music: 'Apple Music',
    bandcamp: 'Bandcamp',
    local: 'Local',
  };

  function formatPlatformLabel(raw: string): string {
    const key = raw.trim().toLowerCase();
    if (PLATFORM_LABELS[key]) return PLATFORM_LABELS[key];
    return raw
      .replace(/[_-]+/g, ' ')
      .replace(/\b\w/g, (c) => c.toUpperCase());
  }

  function applyDir(n: number): number {
    return sortDir === 'asc' ? n : -n;
  }

  // Dynamic filter option lists collected from loaded entities
  let availableSources = $derived.by(() => {
    const set = new Set<string>();
    for (const s of lib.playlistSources) set.add(s.toLowerCase());
    for (const p of lib.filteredPlaylists) if (p.source) set.add(p.source.toLowerCase());
    for (const a of lib.filteredArtists) for (const p of refPlatforms(a.references, 'source')) set.add(p);
    for (const al of lib.filteredAlbums) for (const p of refPlatforms(al.references, 'source')) set.add(p);
    for (const t of lib.filteredTracks) for (const p of refPlatforms(t.references, 'source')) set.add(p);
    return [...set].sort();
  });

  let availableProviders = $derived.by(() => {
    const set = new Set<string>();
    for (const a of lib.filteredArtists) for (const p of refPlatforms(a.references, 'provider')) set.add(p);
    for (const al of lib.filteredAlbums) for (const p of refPlatforms(al.references, 'provider')) set.add(p);
    for (const t of lib.filteredTracks) for (const p of refPlatforms(t.references, 'provider')) set.add(p);
    for (const t of albumTracks) for (const p of refPlatforms(t.references, 'provider')) set.add(p);
    for (const t of artistTracks) for (const p of refPlatforms(t.references, 'provider')) set.add(p);
    return [...set].sort();
  });

  function hasMetadataRef(refs: { ref_type: string }[] | undefined): boolean {
    return (refs ?? []).some((r) => r.ref_type.toLowerCase() === 'metadata');
  }

  function matchesMetadata(refs: { ref_type: string }[] | undefined): boolean {
    if (!metadataFilter) return true;
    const enriched = hasMetadataRef(refs);
    return metadataFilter === 'enriched' ? enriched : !enriched;
  }

  function matchesAudio(t: { file_path: string | null; quality?: { lossless: boolean } | null }): boolean {
    if (!audioFilter) return true;
    if (audioFilter === 'missing') return !t.file_path;
    if (!t.file_path) return false;
    if (audioFilter === 'lossless') return Boolean(t.quality?.lossless);
    if (audioFilter === 'lossy') return t.quality != null && !t.quality.lossless;
    return true;
  }

  function matchesGenre(genre: string | null | undefined): boolean {
    if (!genreFilter) return true;
    return (genre ?? '').toLowerCase() === genreFilter.toLowerCase();
  }

  let availableGenres = $derived.by(() => {
    const set = new Set<string>();
    for (const t of lib.filteredTracks) if (t.genre) set.add(t.genre);
    for (const t of albumTracks) if (t.genre) set.add(t.genre);
    for (const t of artistTracks) if (t.genre) set.add(t.genre);
    for (const t of playlistTracks) if (t.genre) set.add(t.genre);
    return [...set].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }));
  });

  let hasActiveFilters = $derived(
    query.trim() !== '' ||
    sourceFilter !== '' ||
    providerFilter !== '' ||
    audioFilter !== '' ||
    genreFilter !== '' ||
    metadataFilter !== '',
  );

  function clearAllFilters() {
    query = '';
    sourceFilter = '';
    providerFilter = '';
    audioFilter = '';
    genreFilter = '';
    metadataFilter = '';
  }

  // ── Filtered & sorted columns (search + filters apply everywhere) ──────────
  let filteredSources = $derived(
    lib.playlistSources.filter((src) => {
      if (sourceFilter && src.toLowerCase() !== sourceFilter.toLowerCase()) return false;
      return matches(query, src);
    }),
  );

  let filteredOwners = $derived(
    lib.playlistOwners.filter((owner) => matches(query, owner)),
  );

  let showUnknownOwner = $derived(
    lib.playlistHasUnknownOwner && matches(query, 'Unknown'),
  );

  let filteredPlaylists = $derived(
    lib.filteredPlaylists
      .filter((p) => {
        if (sourceFilter && p.source.toLowerCase() !== sourceFilter.toLowerCase()) return false;
        return matches(query, p.name, p.source, p.owner);
      })
      .toSorted((a, b) => {
        if (sortBy === 'added') return applyDir(a.id - b.id);
        if (sortBy === 'source') return applyDir(cmpStr(a.source, b.source) || cmpStr(a.name, b.name));
        return applyDir(cmpStr(a.name, b.name));
      }),
  );

  let filteredPlaylistTracks = $derived(
    playlistTracks
      .filter((t) =>
        matchesAudio(t) &&
        matchesGenre(t.genre) &&
        matches(query, t.title, t.artists.map((a) => a.name).join(' '), t.album?.title, t.genre),
      )
      .toSorted((a, b) => {
        if (sortBy === 'added') return applyDir(a.id - b.id);
        if (sortBy === 'duration') return applyDir((a.duration ?? 0) - (b.duration ?? 0));
        if (sortBy === 'artist') return applyDir(cmpStr(a.artists[0]?.name, b.artists[0]?.name) || cmpStr(a.title, b.title));
        return applyDir(cmpStr(a.title, b.title));
      }),
  );

  let filteredArtists = $derived(
    lib.filteredArtists
      .filter((a) =>
        matchesRef(a.references, 'source', sourceFilter) &&
        matchesRef(a.references, 'provider', providerFilter) &&
        matchesMetadata(a.references) &&
        matches(query, a.name),
      )
      .toSorted((a, b) => {
        if (sortBy === 'added') return applyDir(a.id - b.id);
        if (sortBy === 'source') {
          return applyDir(
            cmpStr(refPlatforms(a.references, 'source')[0], refPlatforms(b.references, 'source')[0]) ||
            cmpStr(a.name, b.name),
          );
        }
        return applyDir(cmpStr(a.name, b.name));
      }),
  );

  let filteredArtistAlbums = $derived(
    artistAlbums
      .filter((a) =>
        matchesRef(a.references, 'source', sourceFilter) &&
        matchesRef(a.references, 'provider', providerFilter) &&
        matchesMetadata(a.references) &&
        matches(query, a.title, a.date, ...a.artists.map((x) => x.name)),
      )
      .toSorted((a, b) => {
        if (sortBy === 'added') return applyDir(a.id - b.id);
        if (sortBy === 'date') return applyDir(cmpStr(a.date, b.date) || cmpStr(a.title, b.title));
        if (sortBy === 'artist') return applyDir(cmpStr(a.artists[0]?.name, b.artists[0]?.name) || cmpStr(a.title, b.title));
        if (sortBy === 'source') {
          return applyDir(
            cmpStr(refPlatforms(a.references, 'source')[0], refPlatforms(b.references, 'source')[0]) ||
            cmpStr(a.title, b.title),
          );
        }
        return applyDir(cmpStr(a.title, b.title));
      }),
  );

  let filteredAllAlbums = $derived(
    lib.filteredAlbums
      .filter((a) =>
        matchesRef(a.references, 'source', sourceFilter) &&
        matchesRef(a.references, 'provider', providerFilter) &&
        matchesMetadata(a.references) &&
        matches(query, a.title, a.date, ...a.artists.map((x) => x.name)),
      )
      .toSorted((a, b) => {
        if (sortBy === 'added') return applyDir(a.id - b.id);
        if (sortBy === 'date') return applyDir(cmpStr(a.date, b.date) || cmpStr(a.title, b.title));
        if (sortBy === 'artist') return applyDir(cmpStr(a.artists[0]?.name, b.artists[0]?.name) || cmpStr(a.title, b.title));
        if (sortBy === 'source') {
          return applyDir(
            cmpStr(refPlatforms(a.references, 'source')[0], refPlatforms(b.references, 'source')[0]) ||
            cmpStr(a.title, b.title),
          );
        }
        return applyDir(cmpStr(a.title, b.title));
      }),
  );

  let activeAlbumTracks = $derived(
    selectedAlbum ? albumTracks : artistTracks,
  );

  let filteredActiveAlbumTracks = $derived(
    activeAlbumTracks
      .filter((t) =>
        matchesRef(t.references, 'source', sourceFilter) &&
        matchesRef(t.references, 'provider', providerFilter) &&
        matchesAudio(t) &&
        matchesGenre(t.genre) &&
        matchesMetadata(t.references) &&
        matches(query, t.title, t.artists.map((a) => a.name).join(' '), t.album?.title, t.genre),
      )
      .toSorted((a, b) => {
        if (sortBy === 'added') return applyDir(a.id - b.id);
        if (sortBy === 'date') return applyDir(cmpStr(a.date, b.date) || cmpStr(a.title, b.title));
        if (sortBy === 'duration') return applyDir((a.duration ?? 0) - (b.duration ?? 0));
        if (sortBy === 'artist') return applyDir(cmpStr(a.artists[0]?.name, b.artists[0]?.name) || cmpStr(a.title, b.title));
        if (sortBy === 'source') {
          return applyDir(
            cmpStr(refPlatforms(a.references, 'source')[0], refPlatforms(b.references, 'source')[0]) ||
            cmpStr(a.title, b.title),
          );
        }
        return applyDir(cmpStr(a.title, b.title));
      }),
  );

  let filteredGlobalTracks = $derived(
    lib.filteredTracks
      .filter((t) =>
        matchesRef(t.references, 'source', sourceFilter) &&
        matchesRef(t.references, 'provider', providerFilter) &&
        matchesAudio(t) &&
        matchesGenre(t.genre) &&
        matchesMetadata(t.references) &&
        matches(query, t.title, t.artists.map((a) => a.name).join(' '), t.album?.title, t.genre),
      )
      .toSorted((a, b) => {
        if (sortBy === 'added') return applyDir(a.id - b.id);
        if (sortBy === 'date') return applyDir(cmpStr(a.date, b.date) || cmpStr(a.title, b.title));
        if (sortBy === 'duration') return applyDir((a.duration ?? 0) - (b.duration ?? 0));
        if (sortBy === 'artist') return applyDir(cmpStr(a.artists[0]?.name, b.artists[0]?.name) || cmpStr(a.title, b.title));
        if (sortBy === 'source') {
          return applyDir(
            cmpStr(refPlatforms(a.references, 'source')[0], refPlatforms(b.references, 'source')[0]) ||
            cmpStr(a.title, b.title),
          );
        }
        return applyDir(cmpStr(a.title, b.title));
      }),
  );

  let playlistPlayableTracks = $derived(
    filteredPlaylistTracks.filter((t) => Boolean(t.file_path)).map(toLibraryTrack),
  );

  let detailPlayableTracks = $derived(
    filteredActiveAlbumTracks.filter((t) => Boolean(t.file_path)),
  );

  let globalPlayableTracks = $derived(
    filteredGlobalTracks.filter((t) => Boolean(t.file_path)),
  );

  // ── Branch & item selection ────────────────────────────────────────────────
  function selectBranch(next: HubBranch) {
    branch = next;
    if (next === 'playlists') {
      updateHash(selectedPlaylist ? `#all/playlists/${selectedPlaylist.id}` : '#all/playlists');
    } else if (next === 'artists') {
      if (selectedArtist && selectedAlbum) updateHash(`#all/artists/${selectedArtist.id}/album/${selectedAlbum.id}`);
      else if (selectedArtist) updateHash(`#all/artists/${selectedArtist.id}`);
      else updateHash('#all/artists');
    } else if (next === 'albums') {
      updateHash(selectedAlbum ? `#all/albums/${selectedAlbum.id}` : '#all/albums');
    } else {
      updateHash('#all/tracks');
    }
  }

  async function selectPlaylist(p: LibraryPlaylistDto) {
    selectedPlaylist = p;
    updateHash(`#all/playlists/${p.id}`);
    playlistTracksLoading = true;
    playlistTracksError = null;
    if (!syncSchedulesLoaded) void loadSyncSchedules();
    try {
      playlistTracks = await getPlaylistTracks(p.id);
    } catch (e: unknown) {
      playlistTracksError = e instanceof Error ? e.message : String(e);
      playlistTracks = [];
    } finally {
      playlistTracksLoading = false;
    }
  }

  async function selectArtist(a: LibraryArtistDto) {
    selectedArtist = a;
    selectedAlbum = null;
    albumTracks = [];
    updateHash(`#all/artists/${a.id}`);
    artistAlbumsLoading = true;
    artistTracksLoading = true;
    try {
      const [albumsRes, tracksRes] = await Promise.all([
        getArtistAlbums(a.id),
        getArtistTracks(a.id),
      ]);
      artistAlbums = albumsRes;
      artistTracks = tracksRes;
    } finally {
      artistAlbumsLoading = false;
      artistTracksLoading = false;
    }
  }

  async function selectAlbum(a: LibraryAlbumDto) {
    selectedAlbum = a;
    if (branch === 'artists' && selectedArtist) {
      updateHash(`#all/artists/${selectedArtist.id}/album/${a.id}`);
    } else {
      updateHash(`#all/albums/${a.id}`);
    }
    albumTracksLoading = true;
    try {
      albumTracks = await getAlbumTracks(a.id);
    } finally {
      albumTracksLoading = false;
    }
  }

  async function playPlaylistFromCard(playlistId: number) {
    if (!player || loadingPlayId != null) return;
    loadingPlayId = playlistId;
    try {
      const tracks = await getPlaylistTracks(playlistId);
      const queue = tracks.filter((t) => Boolean(t.file_path)).map(toLibraryTrack);
      if (queue.length > 0) player.play(queue[0], queue);
    } finally {
      if (loadingPlayId === playlistId) loadingPlayId = null;
    }
  }

  function playAll(queue: LibraryTrackDto[]) {
    if (!player || queue.length === 0) return;
    player.play(queue[0], queue);
  }

  // ── Restore sub-route from hash on mount ───────────────────────────────────
  let hashHydrated = false;
  $effect(() => {
    if (hashHydrated) return;
    hashHydrated = true;
    const raw = location.hash.replace('#', '');
    const p = raw.split('/');
    if (p[0] !== 'all') return;
    const sub = p[1];
    if (sub === 'artists' || sub === 'albums' || sub === 'tracks' || sub === 'playlists') {
      branch = sub;
    }
  });

  // ── Context menus ──────────────────────────────────────────────────────────
  function playlistMenu(p: LibraryPlaylistDto): ContextMenuItem[] {
    const items: ContextMenuItem[] = [
      { label: 'Show tracks', icon: 'bulletlist', onSelect: () => void selectPlaylist(p) },
      { label: 'Open playlist page', icon: 'external-link', onSelect: () => runNavigation(() => lib.drillIntoPlaylist(p)) },
    ];
    if (player) {
      items.push({ label: 'Play playlist', icon: 'play', onSelect: () => void playPlaylistFromCard(p.id) });
    }
    if (p.source_url) {
      const url = p.source_url;
      items.push({ label: 'Open source', icon: 'external-link', onSelect: () => window.open(url, '_blank', 'noopener,noreferrer') });
    }
    items.push(
      { type: 'separator' },
      {
        label: 'Delete playlist',
        icon: 'trash',
        danger: true,
        onSelect: () => {
          void lib.handleDeletePlaylist(p.id).then(() => {
            if (selectedPlaylist?.id === p.id) { selectedPlaylist = null; playlistTracks = []; }
          });
        },
      },
    );
    return items;
  }

  function artistMenu(a: LibraryArtistDto): ContextMenuItem[] {
    return [
      { label: 'Show albums', icon: 'album', onSelect: () => void selectArtist(a) },
      { label: 'Edit artist', icon: 'pencil', onSelect: () => lib.startEditArtist(a) },
      { label: 'Open artist page', icon: 'external-link', onSelect: () => runNavigation(() => lib.drillIntoArtist(a)) },
      { type: 'separator' },
      {
        label: 'Delete artist',
        icon: 'trash',
        danger: true,
        onSelect: () => {
          void lib.handleDeleteArtist(a.id).then(() => {
            if (selectedArtist?.id === a.id) { selectedArtist = null; artistAlbums = []; artistTracks = []; }
          });
        },
      },
    ];
  }

  function albumMenu(a: LibraryAlbumDto): ContextMenuItem[] {
    return [
      { label: 'Show tracks', icon: 'bulletlist', onSelect: () => void selectAlbum(a) },
      { label: 'Edit album', icon: 'pencil', onSelect: () => lib.startEditAlbum(a) },
      { label: 'Open album page', icon: 'external-link', onSelect: () => runNavigation(() => lib.drillIntoAlbum(a)) },
      { type: 'separator' },
      {
        label: 'Delete album',
        icon: 'trash',
        danger: true,
        onSelect: () => {
          void lib.handleDeleteAlbum(a.id).then(() => {
            if (selectedAlbum?.id === a.id) { selectedAlbum = null; albumTracks = []; }
          });
        },
      },
    ];
  }

  function trackMenu(t: LibraryTrackDto, queue: LibraryTrackDto[]): ContextMenuItem[] {
    const items: ContextMenuItem[] = [];
    if (player && t.file_path) {
      items.push({
        label: player.isPlaying(t.id) ? 'Pause' : 'Play',
        icon: player.isPlaying(t.id) ? 'pause' : 'play',
        onSelect: () => player.play(t, queue),
      });
    }
    items.push({ label: 'Edit metadata', icon: 'pencil', onSelect: () => lib.startEditTrack(t) });
    if (t.album?.id) {
      const id = t.album.id;
      items.push({ label: 'Open album', icon: 'album', onSelect: () => runNavigation(() => lib.navigate('albums', undefined, id)) });
    }
    if (t.artists[0]?.id) {
      const id = t.artists[0].id;
      items.push({ label: 'Open artist', icon: 'user', onSelect: () => runNavigation(() => lib.navigate('artists', id)) });
    }
    items.push(
      { type: 'separator' },
      { label: 'Delete track', icon: 'trash', danger: true, onSelect: () => void lib.handleDeleteTrack(t.id) },
    );
    return items;
  }

  const HUB_ITEMS: { id: HubBranch; label: string; icon: string; count: () => number; sepBefore?: boolean }[] = [
    { id: 'tracks', label: 'Tracks', icon: 'music', count: () => lib.counts.tracks_finalized },
    { id: 'albums', label: 'Albums', icon: 'album', count: () => lib.counts.albums },
    { id: 'artists', label: 'Artists', icon: 'mic', count: () => lib.counts.artists },
    { id: 'playlists', label: 'Playlists', icon: 'bulletlist', count: () => lib.counts.playlists, sepBefore: true },
  ];
</script>

<LibraryOptions>
  {#snippet search()}
    <i class="pxi pxi-search" aria-hidden="true"></i>
    <input
      class="search"
      aria-label="Search across visible columns"
      placeholder="Search visible columns… (highlights matches)"
      bind:value={query}
      onkeydown={(e) => {
        if (e.key === 'Escape' && query) {
          e.stopPropagation();
          query = '';
        }
      }}
    />
    {#if query}
      <button
        type="button"
        class="search-clear"
        aria-label="Clear search"
        onclick={() => { query = ''; }}
      >
        ×
      </button>
    {/if}
  {/snippet}
  {#snippet children()}
    <div class="opt-row all-controls">
      <div class="control-group" role="group" aria-label="Filters">
        <Select
          ariaLabel="Filter by source"
          title="Filter by source"
          bind:value={sourceFilter}
          active={sourceFilter !== ''}
          options={[
            { value: '', label: 'All sources' },
            ...availableSources.map((src) => ({ value: src, label: formatPlatformLabel(src) })),
          ]}
        />
        <Select
          ariaLabel="Filter by provider"
          title="Filter by provider"
          bind:value={providerFilter}
          active={providerFilter !== ''}
          options={[
            { value: '', label: 'All providers' },
            ...availableProviders.map((prov) => ({ value: prov, label: formatPlatformLabel(prov) })),
          ]}
        />
        <Select
          ariaLabel="Filter by audio quality"
          title="Filter by audio quality"
          bind:value={audioFilter}
          active={audioFilter !== ''}
          options={[
            { value: '', label: 'All audio' },
            { value: 'lossless', label: 'Lossless' },
            { value: 'lossy', label: 'Lossy' },
            { value: 'missing', label: 'Missing file' },
          ]}
        />
        <Select
          ariaLabel="Filter by genre"
          title="Filter by genre"
          bind:value={genreFilter}
          active={genreFilter !== ''}
          options={[
            { value: '', label: 'All genres' },
            ...availableGenres.map((g) => ({ value: g, label: g })),
          ]}
        />
        <Select
          ariaLabel="Filter by metadata"
          title="Filter by metadata"
          bind:value={metadataFilter}
          active={metadataFilter !== ''}
          options={[
            { value: '', label: 'All metadata' },
            { value: 'enriched', label: 'Enriched' },
            { value: 'missing', label: 'No metadata' },
          ]}
        />
      </div>

      <span class="controls-sep" aria-hidden="true"></span>

      <div class="sort-group" class:active={sortBy !== 'name' || sortDir !== 'asc'} role="group" aria-label="Sorting">
        <span class="sort-prefix" aria-hidden="true">Sort</span>
        <div class="sort-select-wrap">
          <Select
            ariaLabel="Sort by"
            title="Sort by"
            bind:value={sortBy}
            active={false}
            options={[
              { value: 'name', label: 'Name' },
              { value: 'added', label: 'Added on' },
              { value: 'date', label: 'Release date' },
              { value: 'artist', label: 'Artist' },
              { value: 'duration', label: 'Duration' },
              { value: 'source', label: 'Source' },
            ]}
          />
        </div>
        <button
          type="button"
          class="sort-dir-toggle"
          title={sortDir === 'asc' ? 'Ascending — click for descending' : 'Descending — click for ascending'}
          aria-label={sortDir === 'asc' ? 'Sort ascending' : 'Sort descending'}
          onclick={() => { sortDir = sortDir === 'asc' ? 'desc' : 'asc'; }}
        >
          <span class="sort-arrow" class:desc={sortDir === 'desc'} aria-hidden="true">↑</span>
        </button>
      </div>

      {#if hasActiveFilters}
        <button type="button" class="btn-header clear-btn" onclick={clearAllFilters}>
          Clear
        </button>
      {/if}
    </div>
    {#if query.trim()}
      <span class="hl-badge">Highlighting “{query.trim()}”</span>
    {/if}
  {/snippet}
</LibraryOptions>

<div class="finder-strip" role="region" aria-label="Library column browser">
  <!-- ── COL 1: HUB ─────────────────────────────────────────────────────── -->
  <section class="finder-col col-hub" aria-label="Library sections">
    <div class="col-header">Library</div>
    <div class="col-list" role="listbox" aria-label="Library sections">
      {#each HUB_ITEMS as item (item.id)}
        {#if item.sepBefore}
          <div class="hub-sep" role="separator" aria-hidden="true"></div>
        {/if}
        <button
          type="button"
          class="col-row"
          class:active={branch === item.id}
          role="option"
          aria-selected={branch === item.id}
          onclick={() => selectBranch(item.id)}
        >
          <span class="row-left">
            <i class="pxi pxi-{item.icon} row-icon" aria-hidden="true"></i>
            <span class="row-label">{item.label}</span>
          </span>
          <span class="row-right">
            <span class="row-count">{item.count()}</span>
            <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
          </span>
        </button>
      {/each}
    </div>
  </section>

  <!-- ── BRANCH: PLAYLISTS ──────────────────────────────────────────────── -->
  {#if branch === 'playlists'}
    <section class="finder-col col-list-narrow" aria-label="Sources">
      <div class="col-header">
        <span>Sources</span>
        <span class="col-count">{filteredSources.length}</span>
      </div>
      <div class="col-list" role="listbox" aria-label="Sources">
        <button
          type="button"
          class="col-row"
          class:active={lib.playlistSource === ''}
          role="option"
          aria-selected={lib.playlistSource === ''}
          onclick={() => { lib.playlistSource = ''; selectedPlaylist = null; playlistTracks = []; }}
        >
          <span class="row-label">All sources</span>
          <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
        </button>
        {#each filteredSources as src (src)}
          <button
            type="button"
            class="col-row"
            class:active={lib.playlistSource === src}
            role="option"
            aria-selected={lib.playlistSource === src}
            onclick={() => { lib.playlistSource = src; selectedPlaylist = null; playlistTracks = []; }}
          >
            <span class="row-label upper"><HighlightText text={src} {query} /></span>
            <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
          </button>
        {/each}
      </div>
    </section>

    <section class="finder-col col-list-narrow" aria-label="Users">
      <div class="col-header">
        <span>Users</span>
        <span class="col-count">{filteredOwners.length + (showUnknownOwner ? 1 : 0)}</span>
      </div>
      <div class="col-list" role="listbox" aria-label="Users">
        <button
          type="button"
          class="col-row"
          class:active={lib.playlistOwner === ''}
          role="option"
          aria-selected={lib.playlistOwner === ''}
          onclick={() => { lib.playlistOwner = ''; selectedPlaylist = null; playlistTracks = []; }}
        >
          <span class="row-label">All users</span>
          <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
        </button>
        {#each filteredOwners as owner (owner)}
          <button
            type="button"
            class="col-row"
            class:active={lib.playlistOwner === owner}
            role="option"
            aria-selected={lib.playlistOwner === owner}
            onclick={() => { lib.playlistOwner = owner; selectedPlaylist = null; playlistTracks = []; }}
          >
            <span class="row-label"><HighlightText text={owner} {query} /></span>
            <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
          </button>
        {/each}
        {#if showUnknownOwner}
          <button
            type="button"
            class="col-row"
            class:active={lib.playlistOwner === '__none__'}
            role="option"
            aria-selected={lib.playlistOwner === '__none__'}
            onclick={() => { lib.playlistOwner = '__none__'; selectedPlaylist = null; playlistTracks = []; }}
          >
            <span class="row-label"><HighlightText text="Unknown" {query} /></span>
            <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
          </button>
        {/if}
      </div>
    </section>

    <section class="finder-col col-gallery" aria-label="Playlists">
      <div class="col-header">
        <span>Playlists</span>
        <span class="col-count">{filteredPlaylists.length}</span>
      </div>
      <div class="col-gallery-body">
        {#if lib.playlistsLoading}
          <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…</p>
        {:else if filteredPlaylists.length === 0}
          <p class="col-status">No playlists match.</p>
        {:else}
          <div class="mini-gallery">
            {#each filteredPlaylists as p (p.id)}
              <div
                class="mini-card"
                role="group"
                class:active={selectedPlaylist?.id === p.id}
                oncontextmenu={(e) => openContextMenu(e, { title: p.name, items: playlistMenu(p) })}
              >
                <button
                  type="button"
                  class="mini-card-btn"
                  onclick={() => void selectPlaylist(p)}
                >
                  <div class="cover-wrap">
                    <PixelCover src={remoteCover(p.cover)} seed="playlist:{p.id}" alt={p.name} />
                  </div>
                  <div class="mini-card-title" title={p.name}>
                    <HighlightText text={p.name} {query} />
                  </div>
                  <div class="mini-card-meta">
                    <span class="upper"><HighlightText text={p.source} {query} /></span>
                    {#if p.owner} · <HighlightText text={p.owner} {query} />{/if}
                  </div>
                </button>
                {#if player}
                  <button
                    type="button"
                    class="mini-play"
                    aria-label="Play {p.name}"
                    disabled={loadingPlayId === p.id}
                    onclick={(e) => { e.stopPropagation(); void playPlaylistFromCard(p.id); }}
                  >
                    <i class="pxi {loadingPlayId === p.id ? 'pxi-loader pxi-spin' : 'pxi-play'}" aria-hidden="true"></i>
                  </button>
                {/if}
              </div>
            {/each}
          </div>
          {#if lib.playlistsHasMore}
            <div class="col-status" use:infiniteScroll={() => lib.loadMorePlaylists()}>
              {#if lib.playlistsLoadingMore}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…{/if}
            </div>
          {/if}
        {/if}
      </div>
    </section>

    {#if selectedPlaylist}
      {@const pl = selectedPlaylist}
      <section class="finder-col col-tracks" aria-label="Playlist tracks">
        <div class="col-header col-header-actions">
          <div class="col-header-title">
            <span class="truncate"><HighlightText text={pl.name} {query} /></span>
            <span class="col-count">{filteredPlaylistTracks.length}</span>
          </div>
          <div class="col-actions">
            {#if player && playlistPlayableTracks.length > 0}
              <button type="button" class="icon-btn" title="Play playlist" aria-label="Play playlist" onclick={() => playAll(playlistPlayableTracks)}>
                <i class="pxi pxi-play" aria-hidden="true"></i>
              </button>
            {/if}
            {#if pl.source_url}
              {@const subscribed = !!findPlaylistSubscription(pl.source_url)}
              <button
                type="button"
                class="icon-btn"
                class:active={subscribed}
                disabled={syncToggling}
                title={subscribed ? 'Remove from scheduled sync' : 'Add to scheduled sync'}
                aria-label={subscribed ? 'Remove from scheduled sync' : 'Add to scheduled sync'}
                onclick={() => void togglePlaylistSync(pl.source_url!, pl.name)}
              >
                <i class="pxi pxi-refresh" aria-hidden="true"></i>
              </button>
            {/if}
            <button
              type="button"
              class="icon-btn danger"
              title="Delete playlist"
              aria-label="Delete playlist"
              onclick={() => void lib.handleDeletePlaylist(pl.id).then(() => { selectedPlaylist = null; playlistTracks = []; })}
            >
              <i class="pxi pxi-trash" aria-hidden="true"></i>
            </button>
          </div>
        </div>
        <div class="col-list">
          {#if playlistTracksLoading}
            <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading tracks…</p>
          {:else if playlistTracksError}
            <p class="col-status err">{playlistTracksError}</p>
          {:else if filteredPlaylistTracks.length === 0}
            <p class="col-status">No tracks match.</p>
          {:else}
            {#each filteredPlaylistTracks as t, i (t.id)}
              {@const lt = toLibraryTrack(t)}
              {@const current = player?.isCurrent(t.id) ?? false}
              {@const playing = player?.isPlaying(t.id) ?? false}
              <button
                type="button"
                class="track-row"
                class:playing={current}
                class:unavailable={!t.file_path}
                onmouseenter={() => hoverItem('track', t.id)}
                onmouseleave={() => unhoverItem('track', t.id)}
                onclick={() => { if (player && t.file_path) player.play(lt, playlistPlayableTracks); }}
                oncontextmenu={(e) => openContextMenu(e, { title: t.title, items: trackMenu(lt, playlistPlayableTracks) })}
              >
                <span class="track-idx">{playing ? '❚❚' : String(i + 1).padStart(2, '0')}</span>
                <span class="track-main">
                  <span class="track-title"><HighlightText text={t.title} {query} /></span>
                  <span class="track-sub">
                    <HighlightText text={t.artists.map((a) => a.name).join(', ') || 'Unknown artist'} {query} />
                    {#if t.album?.title} · <HighlightText text={t.album.title} {query} />{/if}
                  </span>
                </span>
                <span class="track-dur">{fmtDuration(t.duration)}</span>
              </button>
            {/each}
          {/if}
        </div>
      </section>
    {/if}

  <!-- ── BRANCH: ARTISTS ────────────────────────────────────────────────── -->
  {:else if branch === 'artists'}
    <section class="finder-col col-list-mid" aria-label="Artists">
      <div class="col-header">
        <span>Artists</span>
        <span class="col-count">{filteredArtists.length}</span>
      </div>
      <div class="col-list" role="listbox" aria-label="Artists">
        {#if lib.artistsLoading}
          <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…</p>
        {:else}
          {#each filteredArtists as a (a.id)}
            <button
              type="button"
              class="col-row"
              class:active={selectedArtist?.id === a.id}
              role="option"
              aria-selected={selectedArtist?.id === a.id}
              onmouseenter={() => hoverItem('artist', a.id)}
              onmouseleave={() => unhoverItem('artist', a.id)}
              onclick={() => void selectArtist(a)}
              oncontextmenu={(e) => openContextMenu(e, { title: a.name, items: artistMenu(a) })}
            >
              <span class="row-left">
                <span class="row-label"><HighlightText text={a.name} {query} /></span>
              </span>
              <span class="row-right">
                <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
              </span>
            </button>
          {/each}
          {#if lib.artistsHasMore}
            <div class="col-status" use:infiniteScroll={() => lib.loadMoreArtists()}>
              {#if lib.artistsLoadingMore}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…{/if}
            </div>
          {/if}
        {/if}
      </div>
    </section>

    {#if selectedArtist}
      <section class="finder-col col-list-mid" aria-label="Albums">
        <div class="col-header col-header-actions">
          <div class="col-header-title">
            <span class="truncate"><HighlightText text={selectedArtist.name} {query} /> — Albums</span>
            <span class="col-count">{filteredArtistAlbums.length}</span>
          </div>
          <div class="col-actions">
            <button type="button" class="icon-btn" title="Edit artist" aria-label="Edit artist" onclick={() => lib.startEditArtist(selectedArtist!)}>
              <i class="pxi pxi-pencil" aria-hidden="true"></i>
            </button>
          </div>
        </div>
        <div class="col-list" role="listbox" aria-label="Albums">
          {#if artistAlbumsLoading}
            <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…</p>
          {:else if filteredArtistAlbums.length === 0}
            <p class="col-status">No albums match.</p>
          {:else}
            {#each filteredArtistAlbums as al (al.id)}
              <button
                type="button"
                class="album-list-row"
                class:active={selectedAlbum?.id === al.id}
                role="option"
                aria-selected={selectedAlbum?.id === al.id}
                onmouseenter={() => hoverItem('album', al.id)}
                onmouseleave={() => unhoverItem('album', al.id)}
                onclick={() => void selectAlbum(al)}
                oncontextmenu={(e) => openContextMenu(e, { title: al.title, items: albumMenu(al) })}
              >
                <span class="track-thumb">
                  <PixelCover src={remoteCover(al.cover)} seed="album:{al.id}" alt={al.title} />
                </span>
                <span class="track-main">
                  <span class="track-title"><HighlightText text={al.title} {query} /></span>
                  <span class="track-sub">{al.date ?? '—'} · {al.album_type}</span>
                </span>
                <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
              </button>
            {/each}
          {/if}
        </div>
      </section>

      <section class="finder-col col-tracks" aria-label="Tracks">
        <div class="col-header col-header-actions">
          <div class="col-header-title">
            <span class="truncate">{selectedAlbum ? selectedAlbum.title : 'All tracks'}</span>
            <span class="col-count">{filteredActiveAlbumTracks.length}</span>
          </div>
          <div class="col-actions">
            {#if player && detailPlayableTracks.length > 0}
              <button type="button" class="icon-btn" title="Play tracks" aria-label="Play tracks" onclick={() => playAll(detailPlayableTracks)}>
                <i class="pxi pxi-play" aria-hidden="true"></i>
              </button>
            {/if}
          </div>
        </div>
        <div class="col-list">
          {#if selectedAlbum ? albumTracksLoading : artistTracksLoading}
            <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading tracks…</p>
          {:else if filteredActiveAlbumTracks.length === 0}
            <p class="col-status">No tracks match.</p>
          {:else}
            {#each filteredActiveAlbumTracks as t, i (t.id)}
              {@const current = player?.isCurrent(t.id) ?? false}
              {@const playing = player?.isPlaying(t.id) ?? false}
              <button
                type="button"
                class="track-row"
                class:playing={current}
                class:unavailable={!t.file_path}
                onmouseenter={() => hoverItem('track', t.id)}
                onmouseleave={() => unhoverItem('track', t.id)}
                onclick={() => { if (player && t.file_path) player.play(t, detailPlayableTracks); }}
                oncontextmenu={(e) => openContextMenu(e, { title: t.title, items: trackMenu(t, detailPlayableTracks) })}
              >
                <span class="track-idx">{playing ? '❚❚' : String(i + 1).padStart(2, '0')}</span>
                <span class="track-main">
                  <span class="track-title"><HighlightText text={t.title} {query} /></span>
                  <span class="track-sub"><HighlightText text={t.album?.title ?? '—'} {query} /></span>
                </span>
                <span class="track-dur">{fmtDuration(t.duration)}</span>
              </button>
            {/each}
          {/if}
        </div>
      </section>
    {/if}

  <!-- ── BRANCH: ALBUMS ─────────────────────────────────────────────────── -->
  {:else if branch === 'albums'}
    <section class="finder-col col-list-wide" aria-label="Albums">
      <div class="col-header">
        <span>Albums</span>
        <span class="col-count">{filteredAllAlbums.length}</span>
      </div>
      <div class="col-list" role="listbox" aria-label="Albums">
        {#if lib.albumsLoading}
          <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…</p>
        {:else if filteredAllAlbums.length === 0}
          <p class="col-status">No albums match.</p>
        {:else}
          {#each filteredAllAlbums as al (al.id)}
            <button
              type="button"
              class="album-list-row"
              class:active={selectedAlbum?.id === al.id}
              role="option"
              aria-selected={selectedAlbum?.id === al.id}
              onmouseenter={() => hoverItem('album', al.id)}
              onmouseleave={() => unhoverItem('album', al.id)}
              onclick={() => void selectAlbum(al)}
              oncontextmenu={(e) => openContextMenu(e, { title: al.title, items: albumMenu(al) })}
            >
              <span class="track-thumb">
                <PixelCover src={remoteCover(al.cover)} seed="album:{al.id}" alt={al.title} />
              </span>
              <span class="track-main">
                <span class="track-title"><HighlightText text={al.title} {query} /></span>
                <span class="track-sub">
                  <HighlightText text={al.artists.map((a) => a.name).join(', ') || 'Unknown'} {query} />
                  {#if al.date} · {al.date}{/if}
                </span>
              </span>
              <i class="pxi pxi-chevron-right row-chevron" aria-hidden="true"></i>
            </button>
          {/each}
          {#if lib.albumsHasMore}
            <div class="col-status" use:infiniteScroll={() => lib.loadMoreAlbums()}>
              {#if lib.albumsLoadingMore}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…{/if}
            </div>
          {/if}
        {/if}
      </div>
    </section>

    {#if selectedAlbum}
      {@const al = selectedAlbum}
      <section class="finder-col col-tracks" aria-label="Album tracks">
        <div class="col-header col-header-actions">
          <div class="col-header-title">
            <span class="truncate"><HighlightText text={al.title} {query} /></span>
            <span class="col-count">{filteredActiveAlbumTracks.length}</span>
          </div>
          <div class="col-actions">
            {#if player && detailPlayableTracks.length > 0}
              <button type="button" class="icon-btn" title="Play album" aria-label="Play album" onclick={() => playAll(detailPlayableTracks)}>
                <i class="pxi pxi-play" aria-hidden="true"></i>
              </button>
            {/if}
            <button type="button" class="icon-btn" title="Edit album" aria-label="Edit album" onclick={() => lib.startEditAlbum(al)}>
              <i class="pxi pxi-pencil" aria-hidden="true"></i>
            </button>
          </div>
        </div>
        <div class="col-list">
          {#if albumTracksLoading}
            <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading tracks…</p>
          {:else if filteredActiveAlbumTracks.length === 0}
            <p class="col-status">No tracks match.</p>
          {:else}
            {#each filteredActiveAlbumTracks as t, i (t.id)}
              {@const current = player?.isCurrent(t.id) ?? false}
              {@const playing = player?.isPlaying(t.id) ?? false}
              <button
                type="button"
                class="track-row"
                class:playing={current}
                class:unavailable={!t.file_path}
                onmouseenter={() => hoverItem('track', t.id)}
                onmouseleave={() => unhoverItem('track', t.id)}
                onclick={() => { if (player && t.file_path) player.play(t, detailPlayableTracks); }}
                oncontextmenu={(e) => openContextMenu(e, { title: t.title, items: trackMenu(t, detailPlayableTracks) })}
              >
                <span class="track-idx">{playing ? '❚❚' : String(i + 1).padStart(2, '0')}</span>
                <span class="track-main">
                  <span class="track-title"><HighlightText text={t.title} {query} /></span>
                  <span class="track-sub"><HighlightText text={t.artists.map((a) => a.name).join(', ') || 'Unknown'} {query} /></span>
                </span>
                <span class="track-dur">{fmtDuration(t.duration)}</span>
              </button>
            {/each}
          {/if}
        </div>
      </section>
    {/if}

  <!-- ── BRANCH: TRACKS ─────────────────────────────────────────────────── -->
  {:else}
    <section class="finder-col col-tracks-wide" aria-label="Tracks">
      <div class="col-header col-header-actions">
        <div class="col-header-title">
          <span>Tracks</span>
          <span class="col-count">{filteredGlobalTracks.length}</span>
        </div>
        <div class="col-actions">
          {#if player && globalPlayableTracks.length > 0}
            <button type="button" class="icon-btn" title="Play filtered tracks" aria-label="Play filtered tracks" onclick={() => playAll(globalPlayableTracks)}>
              <i class="pxi pxi-play" aria-hidden="true"></i>
            </button>
          {/if}
        </div>
      </div>
      <div class="col-list">
        {#if lib.tracksLoading}
          <p class="col-status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading tracks…</p>
        {:else if filteredGlobalTracks.length === 0}
          <p class="col-status">No tracks match.</p>
        {:else}
          {#each filteredGlobalTracks as t, i (t.id)}
            {@const current = player?.isCurrent(t.id) ?? false}
            {@const playing = player?.isPlaying(t.id) ?? false}
            <button
              type="button"
              class="track-row"
              class:playing={current}
              class:unavailable={!t.file_path}
              onmouseenter={() => hoverItem('track', t.id)}
              onmouseleave={() => unhoverItem('track', t.id)}
              onclick={() => { if (player && t.file_path) player.play(t, globalPlayableTracks); }}
              oncontextmenu={(e) => openContextMenu(e, { title: t.title, items: trackMenu(t, globalPlayableTracks) })}
            >
              <span class="track-thumb">
                <PixelCover src={remoteCover(t.cover)} seed={trackCoverSeed(t)} alt={t.title} />
              </span>
              <span class="track-main">
                <span class="track-title"><HighlightText text={t.title} {query} /></span>
                <span class="track-sub">
                  <HighlightText text={t.artists.map((a) => a.name).join(', ') || 'Unknown'} {query} />
                  {#if t.album?.title} · <HighlightText text={t.album.title} {query} />{/if}
                </span>
              </span>
              <span class="track-dur">{fmtDuration(t.duration)}</span>
            </button>
          {/each}
          {#if lib.tracksHasMore}
            <div class="col-status" use:infiniteScroll={() => lib.loadMoreTracks()}>
              {#if lib.tracksLoadingMore}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…{/if}
            </div>
          {/if}
        {/if}
      </div>
    </section>
  {/if}
</div>

<style>
  .all-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .control-group {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .controls-sep {
    width: 1px;
    height: 22px;
    background: var(--border-strong);
    margin: 0 4px;
    flex-shrink: 0;
  }
  .sort-group {
    display: inline-flex;
    align-items: stretch;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: transparent;
    overflow: hidden;
    transition: border-color var(--motion-fast) var(--ease-out), background-color var(--motion-fast) var(--ease-out);
  }
  .sort-group:hover {
    border-color: var(--border-heavy, var(--border-strong));
  }
  .sort-group.active {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: var(--accent-muted);
  }
  .sort-prefix {
    display: inline-flex;
    align-items: center;
    padding: 0 8px 0 10px;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 500;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted-2);
    border-right: 1px solid var(--border);
  }
  .sort-group.active .sort-prefix {
    color: var(--accent);
    border-right-color: color-mix(in srgb, var(--accent) 30%, transparent);
  }
  .sort-select-wrap :global(button),
  .sort-select-wrap :global(select) {
    border: none !important;
    border-radius: 0 !important;
    background: transparent !important;
    min-height: 34px;
  }
  .sort-dir-toggle {
    display: inline-grid;
    place-items: center;
    width: 34px;
    min-height: 34px;
    padding: 0;
    border: none;
    border-left: 1px solid var(--border);
    background: transparent;
    color: var(--text);
    font-family: var(--font-mono);
    font-size: 14px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color var(--motion-fast) var(--ease-out), color var(--motion-fast) var(--ease-out);
  }
  .sort-group.active .sort-dir-toggle {
    color: var(--accent);
    border-left-color: color-mix(in srgb, var(--accent) 30%, transparent);
  }
  .sort-dir-toggle:hover {
    background: var(--surface-2);
    color: var(--text-bright);
  }
  .sort-arrow {
    display: inline-block;
    line-height: 1;
    transition: transform 180ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .sort-arrow.desc {
    transform: rotate(180deg);
  }
  .clear-btn {
    color: var(--muted);
    font-size: 12px;
  }
  .clear-btn:hover { color: var(--text-bright); }

  .search-clear {
    margin-left: auto;
    border: none;
    background: none;
    color: var(--muted-2);
    font-size: 16px;
    line-height: 1;
    cursor: pointer;
    padding: 0 4px;
  }
  .search-clear:hover { color: var(--text-bright); }

  .hl-badge {
    display: inline-flex;
    align-items: center;
    padding: 3px 8px;
    border-radius: 999px;
    background: #ffe047;
    color: #171717;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
  }

  /* ── Finder horizontal column strip ───────────────────────────────────── */
  .finder-strip {
    display: flex;
    align-items: stretch;
    min-height: 520px;
    height: calc(100vh - var(--library-header-height, 120px) - 110px);
    max-height: 820px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    overflow-x: auto;
    overflow-y: hidden;
    background: var(--surface, transparent);
  }

  .finder-col {
    display: flex;
    flex-direction: column;
    flex: 0 0 auto;
    min-width: 0;
    min-height: 0;
    border-right: 1px solid var(--border);
  }
  .finder-col:last-child { border-right: none; }

  .col-hub { width: 176px; }
  .col-list-narrow { width: 185px; }
  .col-list-mid { width: 240px; }
  .col-list-wide { flex: 1 1 320px; min-width: 280px; }
  .col-gallery { flex: 1 1 320px; min-width: 280px; }
  .col-tracks { flex: 1 1 320px; min-width: 300px; }
  .col-tracks-wide { flex: 1 1 420px; min-width: 320px; }

  .col-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--border);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--muted-2);
    flex-shrink: 0;
  }
  .col-header-actions {
    justify-content: flex-start;
    gap: 8px;
    padding: 6px 12px;
  }
  .col-header-title { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .truncate { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .col-count { font-variant-numeric: tabular-nums; opacity: 0.75; }
  .col-actions { display: flex; align-items: center; gap: 4px; flex-shrink: 0; margin-left: 2px; }

  .icon-btn {
    display: inline-grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .icon-btn:hover { background: var(--surface-2); color: var(--text-bright); }
  .icon-btn.active { color: var(--accent); background: var(--accent-muted); border-color: color-mix(in srgb, var(--accent) 45%, transparent); }
  .icon-btn.danger:hover { color: var(--error, #e05); }

  .col-list {
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    overflow-y: auto;
  }

  .hub-sep {
    height: 1px;
    margin: 6px 10px;
    background: var(--border);
    opacity: 0.7;
  }

  .col-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    padding: 7px 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font-family: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
    transition: background-color var(--motion-fast) var(--ease-out), color var(--motion-fast) var(--ease-out);
  }
  .col-row:hover { background: var(--surface-2); }
  .col-row.active {
    background: var(--accent-muted);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    color: var(--accent);
    font-weight: 500;
  }
  .row-left { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .row-right { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }
  .row-icon { font-size: 15px; flex-shrink: 0; opacity: 0.85; }
  .row-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row-count { font-family: var(--font-mono); font-size: 11px; color: var(--muted-2); font-variant-numeric: tabular-nums; }
  .row-chevron { font-size: 12px; opacity: 0.4; }
  .col-row.active .row-chevron { opacity: 1; }
  .upper { text-transform: uppercase; letter-spacing: 0.04em; font-size: 12px; }

  /* ── Gallery column ───────────────────────────────────────────────────── */
  .col-gallery-body {
    flex: 1 1 auto;
    padding: 12px;
    overflow-y: auto;
  }
  .mini-gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(128px, 1fr));
    gap: 10px;
  }
  .mini-card {
    position: relative;
    border-radius: var(--radius-control);
    border: 1px solid transparent;
    padding: 6px;
    transition: background-color var(--motion-fast) var(--ease-out), border-color var(--motion-fast) var(--ease-out);
  }
  .mini-card:hover { background: var(--surface-2); }
  .mini-card.active {
    background: var(--accent-muted);
    border-color: color-mix(in srgb, var(--accent) 50%, transparent);
  }
  .mini-card-btn {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font-family: inherit;
    text-align: left;
    cursor: pointer;
  }
  .mini-card-title {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-bright);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mini-card-meta {
    font-size: 11px;
    color: var(--muted-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mini-play {
    position: absolute;
    top: 12px;
    left: 12px;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    padding: 0;
    border: none;
    border-radius: var(--radius-control);
    background: var(--text-bright);
    color: var(--bg);
    opacity: 0;
    cursor: pointer;
    transition: opacity var(--motion-fast) var(--ease-out);
  }
  .mini-card:hover .mini-play,
  .mini-play:focus-visible { opacity: 1; }

  .album-list-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    transition: background-color var(--motion-fast) var(--ease-out), border-color var(--motion-fast) var(--ease-out);
  }
  .album-list-row:hover { background: var(--surface-2); }
  .album-list-row.active {
    background: var(--accent-muted);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .album-list-row.active .track-title { color: var(--accent); }
  .album-list-row.active .row-chevron { opacity: 1; color: var(--accent); }

  /* ── Tracks column ────────────────────────────────────────────────────── */
  .track-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    max-width: 560px;
    padding: 7px 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font-family: inherit;
    text-align: left;
    cursor: pointer;
  }
  .track-row:hover { background: var(--surface-2); }
  .track-row.playing .track-title { color: var(--live); }
  .track-row.unavailable { opacity: 0.45; }
  .track-idx {
    width: 24px;
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--muted-2);
    text-align: center;
  }
  .track-thumb {
    width: 32px;
    height: 32px;
    flex-shrink: 0;
    border-radius: 3px;
    overflow: hidden;
  }
  .track-main {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    flex: 1 1 auto;
  }
  .track-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-bright);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .track-sub {
    font-size: 11px;
    color: var(--muted-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .track-dur {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--muted-2);
    font-variant-numeric: tabular-nums;
  }

  .col-status {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 18px 12px;
    font-size: 12px;
    color: var(--muted-2);
    margin: 0;
  }
  .col-status.err { color: var(--error, #e05); }
</style>
