<script lang="ts">
  import { onMount } from 'svelte';
  import { getMissingLyricsTracks, type MissingLyricsTrackDto } from './api';
  import { debounce } from './utils/debounce';

  const PAGE_SIZE = 50;

  let tracks = $state<MissingLyricsTrackDto[]>([]);
  let total = $state(0);
  let query = $state('');
  let loading = $state(true);
  let loadingMore = $state(false);
  let error: string | null = $state(null);

  const hasMore = $derived(tracks.length < total);

  export async function load() {
    loading = true;
    error = null;
    try {
      const page = await getMissingLyricsTracks({ limit: PAGE_SIZE, offset: 0, q: query });
      tracks = page.items;
      total = page.total;
    } catch (e: unknown) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  async function loadMore() {
    if (loadingMore || !hasMore) return;
    loadingMore = true;
    error = null;
    try {
      const page = await getMissingLyricsTracks({
        limit: PAGE_SIZE,
        offset: tracks.length,
        q: query,
      });
      tracks = [...tracks, ...page.items];
      total = page.total;
    } catch (e: unknown) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loadingMore = false;
    }
  }

  const debouncedSearch = debounce(() => {
    void load();
  }, 250);

  onMount(load);

  function meta(t: MissingLyricsTrackDto): string {
    return [t.artists.join(', '), t.album].filter(Boolean).join(' · ');
  }
</script>

<section class="ml">
  <header class="ml-head">
    <div class="ml-heading">
      <h2><i class="pxi pxi-music" aria-hidden="true"></i>Tracks without lyrics ({total})</h2>
      <p class="ml-desc">
        Finalized library tracks on disk that do not have a <code>.lrc</code> sidecar yet.
      </p>
    </div>
    <button class="btn-secondary btn-sm ml-refresh" onclick={load} disabled={loading}>
      <i class="pxi {loading ? 'pxi-loader pxi-spin' : 'pxi-refresh'}" aria-hidden="true"></i>Refresh
    </button>
  </header>

  <div class="ml-controls">
    <input
      class="ml-search"
      type="search"
      placeholder="Filter by title, artist or album…"
      bind:value={query}
      oninput={debouncedSearch}
      aria-label="Filter tracks without lyrics"
    />
  </div>

  {#if loading && tracks.length === 0}
    <p class="ml-status" role="status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Scanning library…</p>
  {:else if error}
    <div class="callout callout-error" role="alert">
      <i class="pxi pxi-square-alert" aria-hidden="true"></i>
      <div class="callout-body"><strong>Couldn't check lyrics.</strong><span>{error}</span></div>
    </div>
  {:else if total === 0}
    <div class="empty">
      <i class="pxi pxi-check" aria-hidden="true"></i>
      <p class="empty-title">{query.trim() ? 'No matching tracks' : 'All tracks have lyrics'}</p>
      <p class="empty-hint">
        {query.trim()
          ? 'Try another search term.'
          : 'Every audio file on disk has a matching .lrc sidecar.'}
      </p>
    </div>
  {:else}
    <ul class="ml-list">
      {#each tracks as track (track.id || track.file_path)}
        <li class="ml-row">
          <div class="ml-info">
            <span class="ml-title">{track.title}</span>
            {#if meta(track)}
              <span class="ml-meta">{meta(track)}</span>
            {/if}
            <span class="ml-path">{track.file_path}</span>
          </div>
        </li>
      {/each}
    </ul>

    {#if hasMore}
      <div class="ml-footer">
        <span class="ml-count">Showing {tracks.length} of {total}</span>
        <button class="btn-secondary btn-sm" onclick={loadMore} disabled={loadingMore}>
          <i class="pxi {loadingMore ? 'pxi-loader pxi-spin' : 'pxi-chevron-down'}" aria-hidden="true"></i>
          {loadingMore ? 'Loading…' : `Load more (${Math.min(PAGE_SIZE, total - tracks.length)})`}
        </button>
      </div>
    {/if}
  {/if}
</section>

<style>
  .ml {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 18px 20px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg, 10px);
    background: var(--bg-elev);
  }
  .ml-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }
  .ml-heading h2 {
    margin: 0;
    font-size: 16px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .ml-desc {
    margin: 4px 0 0;
    font-size: 13px;
    color: var(--muted);
  }
  .ml-controls {
    display: flex;
  }
  .ml-search {
    width: 100%;
    max-width: 360px;
    padding: 7px 10px;
    font-size: 13px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md, 8px);
    background: var(--bg);
    color: var(--text);
  }
  .ml-status {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .ml-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 420px;
    overflow-y: auto;
  }
  .ml-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md, 8px);
    background: var(--bg);
  }
  .ml-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .ml-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ml-meta {
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ml-path {
    font-size: 11px;
    color: var(--muted);
    opacity: 0.8;
    font-family: var(--font-mono, monospace);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ml-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-top: 4px;
  }
  .ml-count {
    font-size: 12px;
    color: var(--muted);
  }
</style>
