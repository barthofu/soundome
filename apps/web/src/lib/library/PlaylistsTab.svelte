<script lang="ts">
  import { getContext } from 'svelte';
  import { lib, LIBRARY_PLAYER, type LibraryPlayer } from './store.svelte';
  import CardActions from './CardActions.svelte';
  import LibraryOptions from './LibraryOptions.svelte';
  import PixelCover from '../PixelCover.svelte';
  import Select from '../Select.svelte';
  import {
    getPlaylistTracks,
    getSyncSchedules,
    createSyncSchedule,
    deleteSyncSchedule,
    type SyncScheduleDto,
  } from '../api';
  import { pop } from '../motion';
  import { runNavigation } from '../navigation-motion';
  import { infiniteScroll } from '../utils/infiniteScroll';
  import { openContextMenu, type ContextMenuItem } from '../contextMenu.svelte';
  import type { LibraryPlaylistDto, LibraryTrackDto, PlaylistTrackDto } from '../types';

  const player = getContext<LibraryPlayer | undefined>(LIBRARY_PLAYER);
  let loadingPlayId: number | null = $state(null);
  let playlistView: 'columns' | 'grid' = $state('columns');

  // ── Scheduled sync (one-click subscribe by source_url) ──────────────────────
  let syncSchedules: SyncScheduleDto[] = $state([]);
  let syncSchedulesLoaded = $state(false);
  let syncToggling = $state(false);
  let syncError: string | null = $state(null);

  async function loadSyncSchedules() {
    try {
      syncSchedules = await getSyncSchedules();
    } catch (e: unknown) {
      syncError = e instanceof Error ? e.message : String(e);
    } finally {
      syncSchedulesLoaded = true;
    }
  }

  function findPlaylistSubscription(url: string): SyncScheduleDto | undefined {
    return syncSchedules.find((s) => s.entity_type === 'playlist' && s.url === url);
  }

  async function togglePlaylistSync(url: string, label: string) {
    syncError = null;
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
    } catch (e: unknown) {
      syncError = e instanceof Error ? e.message : String(e);
    } finally {
      syncToggling = false;
    }
  }

  $effect(() => {
    if (lib.drillPlaylistId != null && !syncSchedulesLoaded) {
      void loadSyncSchedules();
    }
  });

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

  let playableTracks = $derived(
    lib.drillPlaylistTracks.filter((t) => Boolean(t.file_path)).map(toLibraryTrack),
  );
  let activeDetailTrack = $derived(
    playableTracks.find((t) => player?.isCurrent(t.id)) ?? null,
  );
  let isDetailPlaying = $derived(
    activeDetailTrack != null && (player?.isPlaying(activeDetailTrack.id) ?? false),
  );

  function playDetailPlaylist() {
    if (!player || playableTracks.length === 0) return;
    if (activeDetailTrack) {
      player.play(activeDetailTrack, playableTracks);
    } else {
      player.play(playableTracks[0], playableTracks);
    }
  }

  async function playPlaylistFromCard(playlistId: number) {
    if (!player || loadingPlayId != null) return;
    loadingPlayId = playlistId;
    try {
      const tracks = await getPlaylistTracks(playlistId);
      const queue = tracks.filter((t) => Boolean(t.file_path)).map(toLibraryTrack);
      if (queue.length > 0) {
        player.play(queue[0], queue);
      }
    } finally {
      if (loadingPlayId === playlistId) loadingPlayId = null;
    }
  }

  function fmtDuration(secs: number | null): string {
    if (secs == null) return '—';
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${m}:${String(s).padStart(2, '0')}`;
  }

  function remoteCover(src: string | null | undefined): string | null {
    return src && /^https?:\/\//.test(src) ? src : null;
  }

  /** Total running time, e.g. 48:31 or 1:12:05. */
  function totalDuration(tracks: PlaylistTrackDto[]): string | null {
    const secs = tracks.reduce((sum, t) => sum + (t.duration ?? 0), 0);
    if (secs <= 0) return null;
    const h = Math.floor(secs / 3600);
    const m = Math.floor((secs % 3600) / 60);
    const s = String(Math.floor(secs % 60)).padStart(2, '0');
    return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
  }

  function playlistMeta(source: string, owner: string | null): string {
    const n = lib.drillPlaylistTracks.length;
    return [source, owner, `${n} track${n !== 1 ? 's' : ''}`, totalDuration(lib.drillPlaylistTracks)].filter(Boolean).join(' · ');
  }

  function playlistCardMenuItems(p: LibraryPlaylistDto): ContextMenuItem[] {
    const items: ContextMenuItem[] = [
      { label: 'Open playlist', icon: 'bulletlist', onSelect: () => runNavigation(() => lib.drillIntoPlaylist(p)) },
    ];
    if (player) {
      items.push({
        label: 'Play playlist',
        icon: 'play',
        disabled: loadingPlayId === p.id,
        onSelect: () => void playPlaylistFromCard(p.id),
      });
    }
    if (p.source_url) {
      const url = p.source_url;
      items.push({
        label: 'Open source',
        icon: 'external-link',
        onSelect: () => window.open(url, '_blank', 'noopener,noreferrer'),
      });
    }
    items.push(
      { type: 'separator' },
      { label: 'Delete playlist', icon: 'trash', danger: true, onSelect: () => lib.handleDeletePlaylist(p.id) },
    );
    return items;
  }

  function playlistTrackMenuItems(t: PlaylistTrackDto): ContextMenuItem[] {
    const items: ContextMenuItem[] = [];
    if (player && t.file_path) {
      const playing = player.isPlaying(t.id);
      items.push({
        label: playing ? 'Pause' : 'Play',
        icon: playing ? 'pause' : 'play',
        onSelect: () => player.play(toLibraryTrack(t), playableTracks),
      });
    }
    if (t.album?.id) {
      const albumId = t.album.id;
      items.push({
        label: 'Open album',
        icon: 'album',
        onSelect: () => runNavigation(() => lib.navigate('albums', undefined, albumId)),
      });
    }
    if (t.artists[0]?.id) {
      const artistId = t.artists[0].id;
      items.push({
        label: 'Open artist',
        icon: 'user',
        onSelect: () => runNavigation(() => lib.navigate('artists', artistId)),
      });
    }
    return items;
  }
</script>

<!-- ── PLAYLIST DETAIL ──────────────────────────────────────────────────────── -->
{#if lib.drillPlaylistId != null}
  {#if lib.drillPlaylistTracksLoading}
    <p class="status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading tracks…</p>
  {:else if lib.drillPlaylistTracksError}
    <div class="callout callout-error" role="alert">
      <i class="pxi pxi-square-alert" aria-hidden="true"></i>
      <div class="callout-body"><strong>Couldn't load tracks</strong><span>{lib.drillPlaylistTracksError}</span></div>
    </div>
  {:else}
    {@const playlist = lib.drillPlaylist}
    {#if playlist}
      <header class="detail-hero">
        <div class="cover-wrap detail-cover">
          <PixelCover src={remoteCover(playlist.cover)} seed="playlist:{playlist.id}" alt={playlist.name} loading="eager" />
        </div>
        <div class="detail-info">
          <h2>{playlist.name}</h2>
          <p class="detail-meta">{playlistMeta(playlist.source, playlist.owner)}</p>
          <div class="detail-actions">
            {#if player}
              <button
                class="btn-primary"
                onclick={playDetailPlaylist}
                disabled={playableTracks.length === 0}
                title={playableTracks.length === 0 ? 'No downloaded tracks in this playlist' : undefined}
              >
                <i class="pxi {isDetailPlaying ? 'pxi-pause' : 'pxi-play'}" aria-hidden="true"></i>
                {isDetailPlaying ? 'Pause' : 'Play'}
              </button>
            {/if}
            {#if playlist.source_url}
              {@const subscribed = !!findPlaylistSubscription(playlist.source_url)}
              <a class="btn-header" href={playlist.source_url} target="_blank" rel="noopener noreferrer">
                Open source <i class="pxi pxi-external-link" aria-hidden="true"></i>
              </a>
              <button
                class="btn-header btn-sync"
                class:active={subscribed}
                disabled={syncToggling}
                onclick={() => togglePlaylistSync(playlist.source_url!, playlist.name)}
              >
                <i class="pxi pxi-refresh" aria-hidden="true"></i>
                {subscribed ? 'Remove from scheduled sync' : 'Add to scheduled sync'}
              </button>
            {/if}
            <CardActions inline title={playlist.name} actions={[
              { label: 'Delete playlist', danger: true, onSelect: () => lib.handleDeletePlaylist(playlist.id) },
            ]} />
          </div>
          {#if syncError}
            <p class="sync-error">{syncError}</p>
          {/if}
        </div>
      </header>
    {:else}
      <p class="status">Loading playlist…</p>
    {/if}

    {#if lib.drillPlaylistTracks.length === 0}
      <div class="empty">
        <i class="pxi pxi-bulletlist" aria-hidden="true"></i>
        <p class="empty-title">No tracks in this playlist.</p>
      </div>
    {:else}
      <div class="table-wrap">
        <table>
          <thead>
            <tr><th>#</th><th>Title</th><th>Artists</th><th>Album</th><th>Genre</th><th>Duration</th></tr>
          </thead>
          <tbody>
            {#each lib.drillPlaylistTracks as t, i (t.id)}
              {@const playable = Boolean(player && t.file_path)}
              {@const current = player?.isCurrent(t.id) ?? false}
              {@const playing = player?.isPlaying(t.id) ?? false}
              <tr
                class:playable
                class:playing={current}
                class:unavailable={t.needs_validation || !t.file_path}
                title={t.needs_validation ? 'Awaiting validation' : !t.file_path ? 'Audio unavailable' : undefined}
                oncontextmenu={(e) => openContextMenu(e, { title: t.title, items: playlistTrackMenuItems(t) })}
                onclick={() => { if (player && t.file_path) player.play(toLibraryTrack(t), playableTracks); }}
              >
                <td class="mono pl-idx">
                  <span class="idx-num">{String(i + 1).padStart(2, '0')}</span>
                  {#if playable}
                    <span class="idx-play" aria-hidden="true">
                      <i class="pxi {playing ? 'pxi-pause' : 'pxi-play'}" use:pop={playing}></i>
                    </span>
                  {/if}
                </td>
                <td class="pl-title">
                  {#if current}<i class="pxi pxi-volume-3 live-glyph" aria-hidden="true"></i>{/if}{t.title}{#if t.needs_validation}<span class="pl-warn-dot" title="Awaiting validation"></span>{/if}
                </td>
                <td class="muted">{t.artists.map(a => a.name).join(', ') || '—'}</td>
                <td class="muted">{t.album?.title ?? '—'}</td>
                <td class="muted">{t.genre ?? '—'}</td>
                <td class="mono">{fmtDuration(t.duration)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  {/if}

<!-- ── PLAYLISTS GRID ─────────────────────────────────────────────────────── -->
{:else if lib.playlistsLoading}
  <p class="status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…</p>
{:else if lib.playlistsError}
  <div class="callout callout-error" role="alert">
    <i class="pxi pxi-square-alert" aria-hidden="true"></i>
    <div class="callout-body"><strong>Couldn't load playlists</strong><span>{lib.playlistsError}</span></div>
  </div>
{:else}
  <LibraryOptions>
    {#snippet search()}
      <i class="pxi pxi-search" aria-hidden="true"></i>
      <input class="search" aria-label="Search playlists" placeholder="Search playlists…" bind:value={lib.playlistSearch} />
    {/snippet}
    {#snippet children()}
      <div class="opt-row filter-controls">
        <Select
          ariaLabel="Filter by source"
          title="Filter by source"
          bind:value={lib.playlistSource}
          active={lib.playlistSource !== ''}
          options={[
            { value: '', label: 'All sources' },
            ...lib.playlistSources.map((src) => ({ value: src, label: src })),
          ]}
        />
        <Select
          ariaLabel="Filter by author"
          title="Filter by author"
          bind:value={lib.playlistOwner}
          active={lib.playlistOwner !== ''}
          options={[
            { value: '', label: 'All authors' },
            ...lib.playlistOwners.map((owner) => ({ value: owner, label: owner })),
            ...(lib.playlistHasUnknownOwner ? [{ value: '__none__', label: 'Unknown' }] : []),
          ]}
        />
      </div>
      <div class="opt-row">
        <button class="btn-header" onclick={lib.handleRefresh} disabled={lib.refreshing}>
          <i class="pxi pxi-refresh" class:pxi-spin={lib.refreshing} aria-hidden="true"></i>
          {lib.refreshing ? 'Refreshing…' : 'Refresh playlists'}
        </button>
      </div>
      <span class="count">{lib.playlistsTotal} playlist{lib.playlistsTotal !== 1 ? 's' : ''}</span>
    {/snippet}
  </LibraryOptions>

  {#if lib.filteredPlaylists.length === 0}
    <div class="empty">
      <i class="pxi pxi-bulletlist" aria-hidden="true"></i>
      <p class="empty-title">No playlists found.</p>
    </div>
  {:else}
    <div class="card-grid">
      {#each lib.filteredPlaylists as p (p.id)}
        <div
          class="card clickable"
          oncontextmenu={(e) => openContextMenu(e, { title: p.name, items: playlistCardMenuItems(p) })}
        >
          <button class="card-main" onclick={() => runNavigation(() => lib.drillIntoPlaylist(p))}>
            <div class="cover-wrap">
              <PixelCover src={remoteCover(p.cover)} seed="playlist:{p.id}" alt={p.name} />
            </div>
            <div class="card-body">
              <div class="card-title" title={p.name}>{p.name}</div>
              <div class="card-meta source">
                {p.source}{#if p.owner} · <span class="owner">{p.owner}</span>{/if}
              </div>
            </div>
          </button>
          {#if player}
            <span class="play-slot">
              <button
                class="artwork-play"
                aria-label="Play {p.name}"
                onclick={(e) => { e.stopPropagation(); void playPlaylistFromCard(p.id); }}
                disabled={loadingPlayId === p.id}
              >
                <i class="pxi {loadingPlayId === p.id ? 'pxi-loader pxi-spin' : 'pxi-play'}" aria-hidden="true"></i>
              </button>
            </span>
          {/if}
          <CardActions title={p.name} actions={[
            { label: 'Delete playlist', danger: true, onSelect: () => lib.handleDeletePlaylist(p.id) },
          ]} />
        </div>
      {/each}
    </div>
    {#if lib.playlistsHasMore}
      <div class="status" use:infiniteScroll={() => lib.loadMorePlaylists()}>
        {#if lib.playlistsLoadingMore}
          <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading more…
        {/if}
      </div>
    {/if}
  {/if}
{/if}

<style>
  .card-main {
    display: block;
    width: 100%;
    min-width: 0;
    padding: 0;
    border: none;
    border-radius: var(--radius-control);
    background: none;
    color: inherit;
    font-family: inherit;
    text-align: left;
    cursor: pointer;
  }
  .source { text-transform: uppercase; letter-spacing: 0.06em; }
  .owner { text-transform: none; letter-spacing: normal; }

  .filter-field {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-width: 0;
  }
  .filter-field .trail {
    position: absolute;
    right: 8px;
    top: 50%;
    translate: 0 -50%;
    font-size: 16px;
    color: var(--muted-2);
    pointer-events: none;
  }
  .filter-select {
    width: auto;
    max-width: 180px;
    min-height: 36px;
    padding: 0 28px 0 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font-family: inherit;
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    appearance: none;
    -webkit-appearance: none;
    text-overflow: ellipsis;
    transition: background-color var(--motion-fast) var(--ease-out), border-color var(--motion-fast) var(--ease-out), color var(--motion-fast) var(--ease-out);
  }
  .filter-select:hover { background: var(--surface-2); border-color: var(--border-heavy); }
  .filter-select.active {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: var(--accent-muted);
  }
  .filter-select option { background: var(--float); color: var(--text); }

  /* Detail hero: no card chrome; the cover carries the hairline. */
  .detail-hero { display: flex; align-items: flex-end; gap: 20px; margin-bottom: 32px; }
  .detail-cover { width: 120px; height: 120px; flex: 0 0 auto; }
  .detail-info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .detail-info h2 { margin: 0; font-size: 28px; line-height: 1.15; letter-spacing: -0.03em; overflow-wrap: anywhere; }
  .detail-meta { margin: 0; font-family: var(--font-mono); font-size: 12px; font-variant-numeric: tabular-nums; color: var(--muted-2); }
  .detail-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 12px; }
  .detail-actions a { text-decoration: none; }
  .btn-sync.active {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: var(--accent-muted);
  }
  .sync-error { margin: 8px 0 0; font-size: 12px; color: var(--error, #e05); }

  .pl-title { font-weight: 500; color: var(--text-bright); }
  tr.playable { cursor: pointer; }
  tr.playable:hover td { background: var(--surface-2); }
  tr.unavailable td { opacity: 0.45; }
  tr.unavailable .pl-title { color: var(--muted); }
  tr.playing .pl-title { color: var(--live); }
  .pl-warn-dot {
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-left: 8px;
    border-radius: 50%;
    background: var(--warning);
    vertical-align: middle;
  }
  .live-glyph { font-size: 16px; margin-right: 6px; vertical-align: -3px; }

  .pl-idx { position: relative; width: 42px; }
  .idx-play { display: none; font-size: 15px; color: var(--text-bright); }
  tr.playable:hover .idx-num,
  tr.playing .idx-num { display: none; }
  tr.playable:hover .idx-play,
  tr.playing .idx-play { display: inline-flex; align-items: center; }

  .play-slot { position: absolute; top: 8px; left: 8px; z-index: 2; display: flex; }
  .artwork-play {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: var(--text-bright);
    color: var(--bg);
    font-size: 24px;
    cursor: pointer;
  }
  .artwork-play:hover:not(:disabled) { background: color-mix(in srgb, var(--text-bright) 86%, var(--bg)); }
  .artwork-play:disabled { border-color: var(--border-strong); background: color-mix(in srgb, var(--bg) 78%, transparent); color: var(--muted); cursor: default; }

  .status { display: flex; align-items: center; justify-content: center; gap: 8px; }
  .status .pxi { font-size: 16px; }

  @media (max-width: 860px), (hover: none) and (pointer: coarse) {
    .filter-field { flex: 1 1 0; }
    .filter-select { width: 100%; max-width: none; min-width: 0; min-height: 44px; font-size: 16px; }
    .detail-hero { align-items: flex-start; gap: 16px; margin-bottom: 24px; }
    .detail-info h2 { font-size: 24px; }
    table { min-width: 600px; }
  }
</style>
