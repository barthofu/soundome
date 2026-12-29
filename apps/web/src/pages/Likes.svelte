<script lang="ts">
  import { onMount, getContext, setContext } from 'svelte';
  import { lib, LIBRARY_PLAYER, createLibraryPlayer } from '../lib/library/store.svelte';
  import { entityCache } from '../lib/library/entityCache.svelte';
  import { GLOBAL_PLAYER, type GlobalPlayer } from '../lib/player';
  import { deleteTrack, getTracksPage } from '../lib/api';
  import TrackTable from '../lib/library/TrackTable.svelte';
  import { runNavigation } from '../lib/navigation-motion';
  import { infiniteScroll } from '../lib/utils/infiniteScroll';
  import { confirmAction, alertMessage } from '../lib/confirmDialog.svelte';
  import type { LibraryTrackDto } from '../lib/types';

  // ── Tabs & server-paginated rated tracks ──────────────────────────────────
  let tab: 'liked' | 'disliked' = $state('liked');
  let search = $state('');
  let deleting = $state(false);

  let trackIds: number[] = $state([]);
  let total = $state(0);
  let page = 0;
  let loading = $state(false);
  let loadingMore = $state(false);
  let error: string | null = $state(null);
  let abort: AbortController | null = null;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

  let filtered = $derived(
    trackIds
      .map((id) => entityCache.getTrack(id))
      .filter((t): t is LibraryTrackDto => t !== undefined && t.rating === tab),
  );
  let hasMore = $derived(trackIds.length < total);

  async function loadPage(reset = true) {
    if (reset) {
      abort?.abort();
      abort = new AbortController();
    }
    const signal = abort?.signal;
    if (reset) {
      if (trackIds.length === 0) loading = true;
    } else {
      loadingMore = true;
    }
    error = null;
    const targetPage = reset ? 1 : page + 1;
    try {
      const res = await getTracksPage({
        page: targetPage,
        pageSize: 60,
        q: search.trim() || undefined,
        filter: tab,
        signal,
      });
      if (signal?.aborted) return;
      entityCache.upsertTracks(res.items);
      const ids = res.items.map((t) => t.id);
      if (reset) {
        trackIds = ids;
      } else {
        const seen = new Set(trackIds);
        trackIds = [...trackIds, ...ids.filter((id) => !seen.has(id))];
      }
      total = res.total;
      page = res.page;
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') return;
      error = e instanceof Error ? e.message : String(e);
    } finally {
      if (!signal?.aborted) {
        loading = false;
        loadingMore = false;
      }
    }
  }

  function loadMore() {
    if (!hasMore || loading || loadingMore) return;
    void loadPage(false);
  }

  function onSearchInput(v: string) {
    search = v;
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => { void loadPage(true); }, 220);
  }

  function switchTab(next: 'liked' | 'disliked') {
    if (tab === next) return;
    void runNavigation(() => {
      tab = next;
      trackIds = [];
      void loadPage(true);
    });
  }

  // ── Playback: share the app-wide player via the same bridge the Library uses.
  const player = getContext<GlobalPlayer>(GLOBAL_PLAYER);
  setContext(LIBRARY_PLAYER, createLibraryPlayer(player, () => filtered));

  onMount(() => {
    void lib.loadCounts();
    void loadPage(true);
    return () => {
      abort?.abort();
      if (searchTimer) clearTimeout(searchTimer);
    };
  });

  async function deleteAllDisliked() {
    const count = lib.counts.disliked;
    if (count === 0) return;
    if (
      !await confirmAction({
        title: 'Delete disliked tracks',
        message: `Delete all ${count} disliked track${count !== 1 ? 's' : ''} from the library? This removes the files from disk.`,
        confirmLabel: 'Delete all',
        danger: true,
      })
    )
      return;
    deleting = true;
    try {
      // Fetch all disliked IDs cleanly in batches of 500
      const res = await getTracksPage({ page: 1, pageSize: 500, filter: 'disliked' });
      for (const t of res.items) {
        await deleteTrack(t.id);
        entityCache.removeTrack(t.id);
      }
      lib.invalidateAll();
      await Promise.all([lib.loadCounts(true), loadPage(true)]);
    } catch (e) {
      void alertMessage(e instanceof Error ? e.message : String(e));
    } finally {
      deleting = false;
    }
  }
</script>

<div class="liked-page">
  <header class="page-head">
    <h1>Liked and disliked</h1>
    {#if !error}
      <p class="page-meta">{lib.counts.liked} liked · {lib.counts.disliked} disliked</p>
    {/if}
  </header>

  <div class="tabs" role="tablist">
    <button
      class="tab"
      class:active={tab === 'liked'}
      role="tab"
      aria-selected={tab === 'liked'}
      onclick={() => switchTab('liked')}
    >
      <i class="pxi pxi-thumbs-up" aria-hidden="true"></i>Liked
      {#if lib.counts.liked > 0}<span class="tab-count">{lib.counts.liked}</span>{/if}
    </button>
    <button
      class="tab"
      class:active={tab === 'disliked'}
      role="tab"
      aria-selected={tab === 'disliked'}
      onclick={() => switchTab('disliked')}
    >
      <i class="pxi pxi-thumbs-down" aria-hidden="true"></i>Disliked
      {#if lib.counts.disliked > 0}<span class="tab-count">{lib.counts.disliked}</span>{/if}
    </button>
  </div>

  {#if loading}
    <p class="status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…</p>
  {:else if error}
    <div class="callout callout-error" role="alert">
      <i class="pxi pxi-square-alert" aria-hidden="true"></i>
      <div class="callout-body"><span>{error}</span></div>
    </div>
  {:else}
    <div class="toolbar">
      <input class="search" placeholder="Search these tracks…" aria-label="Search these tracks" value={search} oninput={(e) => onSearchInput(e.currentTarget.value)} />
      {#if tab === 'disliked' && lib.counts.disliked > 0}
        <button class="btn-danger btn-sm" onclick={deleteAllDisliked} disabled={deleting}>
          <i class="pxi {deleting ? 'pxi-loader pxi-spin' : 'pxi-trash'}" aria-hidden="true"></i>
          {deleting ? 'Deleting…' : `Delete all (${lib.counts.disliked})`}
        </button>
      {/if}
      <span class="count">{total} track{total !== 1 ? 's' : ''}</span>
    </div>

    {#if filtered.length === 0}
      <div class="empty">
        <i class="pxi {search.trim() ? 'pxi-search' : tab === 'liked' ? 'pxi-thumbs-up' : 'pxi-thumbs-down'}" aria-hidden="true"></i>
        {#if search.trim()}
          <p class="empty-title">No matches.</p>
        {:else if tab === 'liked'}
          <p class="empty-hint">No liked tracks yet. Tap the <i class="pxi pxi-thumbs-up inline-icon" role="img" aria-label="like button"></i> on any track to like it.</p>
        {:else}
          <p class="empty-hint">Nothing disliked. Tap the <i class="pxi pxi-thumbs-down inline-icon" role="img" aria-label="dislike button"></i> on a track to send it here for cleanup.</p>
        {/if}
      </div>
    {:else}
      <TrackTable tracks={filtered} showAlbumCol={true} showDelete={tab === 'disliked'} />
      {#if hasMore}
        <div class="status" use:infiniteScroll={loadMore}>
          {#if loadingMore}
            <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading more…
          {/if}
        </div>
      {/if}
    {/if}
  {/if}
</div>

<style>
  .liked-page {
    padding: var(--space-page);
    display: flex;
    flex-direction: column;
  }

  .page-head {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 16px;
  }
  h1 {
    margin: 0;
    font-size: 28px;
    font-weight: 600;
    line-height: 1.1;
    letter-spacing: -0.035em;
  }
  @media (min-width: 768px) {
    h1 { font-size: 32px; }
  }
  .page-meta {
    margin: 0;
    font-family: var(--font-mono);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--muted-2);
  }

  .tab-count {
    font-variant-numeric: tabular-nums;
    letter-spacing: 0;
    color: var(--muted-2);
  }
  .tab.active .tab-count { color: var(--accent); }

  .status {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .status .pxi { font-size: 16px; }

  /* The thumbs glyph sits in the sentence like a word. */
  .inline-icon {
    font-size: 16px;
    vertical-align: -2px;
    color: var(--text);
  }
</style>
