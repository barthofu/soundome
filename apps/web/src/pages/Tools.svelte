<script lang="ts">
  import { onMount } from 'svelte';
  import BackfillPanel from '../lib/BackfillPanel.svelte';
  import MissingFiles from '../lib/MissingFiles.svelte';
  import MissingLyrics from '../lib/MissingLyrics.svelte';
  import { runNavigation } from '../lib/navigation-motion';
  import { confirmAction } from '../lib/confirmDialog.svelte';
  import Checkbox from '../lib/Checkbox.svelte';
  import {
    embedArtwork,
    backfillFingerprints,
    backfillLyrics,
    getStorageStats,
    getSyncSchedules,
    createSyncSchedule,
    updateSyncSchedule,
    deleteSyncSchedule,
    triggerSyncSchedule,
    getSyncSettings,
    updateSyncSettings,
    triggerAllSyncSchedules,
  } from '../lib/api';
  import type { StorageStatsDto, SyncScheduleDto, SyncSettingsDto } from '../lib/api';

  type Tab = 'artwork' | 'fingerprints' | 'lyrics' | 'missing' | 'sync' | 'storage';

  let {
    initialTab = 'artwork',
  }: {
    initialTab?: Tab;
  } = $props();

  // svelte-ignore state_referenced_locally
  let activeTab: Tab = $state(initialTab);

  function switchTab(tab: Tab) {
    if (tab === activeTab) return;
    void runNavigation(() => { activeTab = tab; });
  }

  // ── Storage ─────────────────────────────────────────────────────────────────
  let stats: StorageStatsDto | null = $state(null);
  let storageLoading = $state(true);
  let storageError: string | null = $state(null);

  async function loadStorage() {
    storageLoading = true;
    storageError = null;
    try {
      stats = await getStorageStats();
    } catch (err: unknown) {
      storageError = err instanceof Error ? err.message : String(err);
    } finally {
      storageLoading = false;
    }
  }

  function formatBytes(bytes: number): string {
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let size = bytes;
    let unitIdx = 0;
    while (size >= 1024 && unitIdx < units.length - 1) {
      size /= 1024;
      unitIdx += 1;
    }
    if (unitIdx === 0) return `${bytes} ${units[0]}`;
    return `${size.toFixed(1)} ${units[unitIdx]}`;
  }

  // ── Sync: global cron settings ───────────────────────────────────────────────
  let settings: SyncSettingsDto | null = $state(null);
  let settingsLoading = $state(true);
  let settingsError: string | null = $state(null);
  let cronDraft = $state('0 0 3 * * *');
  let enabledDraft = $state(true);
  let savingSettings = $state(false);
  let runningAll = $state(false);
  let runAllMsg: string | null = $state(null);

  async function loadSettings() {
    settingsLoading = true;
    settingsError = null;
    try {
      settings = await getSyncSettings();
      cronDraft = settings.cron_expression;
      enabledDraft = settings.enabled;
    } catch (e: unknown) {
      settingsError = e instanceof Error ? e.message : String(e);
    } finally {
      settingsLoading = false;
    }
  }

  async function handleSaveSettings(e: SubmitEvent) {
    e.preventDefault();
    if (!cronDraft.trim()) return;
    savingSettings = true;
    settingsError = null;
    try {
      settings = await updateSyncSettings({
        cron_expression: cronDraft.trim(),
        enabled: enabledDraft,
      });
    } catch (e: unknown) {
      settingsError = e instanceof Error ? e.message : String(e);
    } finally {
      savingSettings = false;
    }
  }

  async function handleRunAll() {
    runningAll = true;
    runAllMsg = null;
    settingsError = null;
    try {
      const res = await triggerAllSyncSchedules();
      runAllMsg = `Started ${res.task_ids.length} sync task(s)`;
      await loadSync();
    } catch (e: unknown) {
      settingsError = e instanceof Error ? e.message : String(e);
    } finally {
      runningAll = false;
      setTimeout(() => (runAllMsg = null), 5000);
    }
  }

  // ── Sync: subscriptions ──────────────────────────────────────────────────────
  let schedules: SyncScheduleDto[] = $state([]);
  let syncLoading = $state(true);
  let syncError: string | null = $state(null);

  let newUrl = $state('');
  let newLabel = $state('');
  let creating = $state(false);
  let createError: string | null = $state(null);

  let triggeringId: number | null = $state(null);
  let triggerMsg: string | null = $state(null);

  async function loadSync() {
    syncLoading = true;
    syncError = null;
    try {
      schedules = await getSyncSchedules();
    } catch (e: unknown) {
      syncError = e instanceof Error ? e.message : String(e);
    } finally {
      syncLoading = false;
    }
  }

  async function handleCreate(e: SubmitEvent) {
    e.preventDefault();
    if (!newUrl.trim()) return;
    creating = true;
    createError = null;
    try {
      await createSyncSchedule({
        url: newUrl.trim(),
        label: newLabel.trim() || null,
      });
      newUrl = '';
      newLabel = '';
      await loadSync();
    } catch (e: unknown) {
      createError = e instanceof Error ? e.message : String(e);
    } finally {
      creating = false;
    }
  }

  async function toggleEnabled(schedule: SyncScheduleDto) {
    try {
      const updated = await updateSyncSchedule(schedule.id, { enabled: !schedule.enabled });
      schedules = schedules.map((s) => (s.id === schedule.id ? updated : s));
    } catch (e: unknown) {
      syncError = e instanceof Error ? e.message : String(e);
    }
  }

  async function handleDelete(id: number) {
    if (!await confirmAction({ title: 'Remove subscription', message: 'Remove this subscription from scheduled sync?', confirmLabel: 'Remove', danger: true })) return;
    try {
      await deleteSyncSchedule(id);
      schedules = schedules.filter((s) => s.id !== id);
    } catch (e: unknown) {
      syncError = e instanceof Error ? e.message : String(e);
    }
  }

  async function handleTrigger(id: number) {
    triggeringId = id;
    triggerMsg = null;
    try {
      const res = await triggerSyncSchedule(id);
      triggerMsg = `Sync started (task #${res.task_id})`;
      await loadSync();
    } catch (e: unknown) {
      triggerMsg = e instanceof Error ? e.message : String(e);
    } finally {
      triggeringId = null;
      setTimeout(() => (triggerMsg = null), 5000);
    }
  }

  function formatDate(dt: string | null): string {
    if (!dt) return '—';
    const d = new Date(dt.replace(' ', 'T'));
    return d.toLocaleString();
  }

  onMount(() => {
    loadStorage();
    loadSettings();
    loadSync();
  });
</script>

<div class="tools-page">
  <header class="page-header">
    <h1>Tools</h1>
    <p class="lede">
      Library maintenance, one-shot backfill tasks, scheduled playlist syncs, and disk usage.
    </p>
  </header>

  <div class="tabs" role="tablist">
    <button class="tab" class:active={activeTab === 'artwork'} onclick={() => switchTab('artwork')}>
      <i class="pxi pxi-image" aria-hidden="true"></i>Artwork
    </button>
    <button class="tab" class:active={activeTab === 'fingerprints'} onclick={() => switchTab('fingerprints')}>
      <i class="pxi pxi-audio-waveform" aria-hidden="true"></i>Fingerprints
    </button>
    <button class="tab" class:active={activeTab === 'lyrics'} onclick={() => switchTab('lyrics')}>
      <i class="pxi pxi-music" aria-hidden="true"></i>Lyrics
    </button>
    <button class="tab" class:active={activeTab === 'missing'} onclick={() => switchTab('missing')}>
      <i class="pxi pxi-unlink" aria-hidden="true"></i>Missing files
    </button>
    <button class="tab" class:active={activeTab === 'sync'} onclick={() => switchTab('sync')}>
      <i class="pxi pxi-refresh" aria-hidden="true"></i>Sync
    </button>
    <button class="tab" class:active={activeTab === 'storage'} onclick={() => switchTab('storage')}>
      <i class="pxi pxi-database" aria-hidden="true"></i>Storage
    </button>
  </div>

  {#if activeTab === 'artwork'}
    <section class="tab-content">
      <BackfillPanel
        title="Embed artwork"
        description="Embed cover art into every library file in place so artwork travels with the audio and shows offline. Missing covers are resolved from each track's references (Spotify oEmbed or YouTube thumbnail). Audio is never re-downloaded or moved."
        icon="image"
        taskType="EmbedArtworkBackfill"
        okLabel="embedded"
        skipHint="Skipped = no cover art could be resolved for the track, or the audio file is missing from disk."
        note="Runs in the background on the shared task queue, so it is safe to leave and come back to. Files that already have embedded art are refreshed in place."
        start={embedArtwork}
      />
    </section>
  {/if}

  {#if activeTab === 'fingerprints'}
    <section class="tab-content">
      <BackfillPanel
        title="Fingerprint library"
        description="Compute an acoustic fingerprint (Chromaprint) for every library track so re-uploads of songs you already own are recognized and quality-compared, even when their tags differ. This needs to run once for tracks that predate fingerprinting."
        icon="audio-waveform"
        taskType="FingerprintBackfill"
        okLabel="fingerprinted"
        skipHint="Skipped = the track is already fingerprinted (safe to re-run), or its audio file is missing from disk."
        note="Runs in the background and is idempotent: already-fingerprinted tracks are skipped, so re-running is cheap. Expect roughly a second or two per track."
        start={backfillFingerprints}
      />
    </section>
  {/if}

  {#if activeTab === 'lyrics'}
    <section class="tab-content">
      <BackfillPanel
        title="Backfill lyrics"
        description="Fetch synchronized (.lrc) or plain lyrics from LRCLIB for every library track that does not have a .lrc sidecar yet. Sidecar files are written next to each audio file for Navidrome and Jellyfin."
        icon="music"
        taskType="LyricsBackfill"
        okLabel="fetched"
        skipHint="Skipped = the track already has a .lrc sidecar, no lyrics were found on LRCLIB, or the audio file is missing."
        note="Runs in the background on the shared task queue and is idempotent: tracks that already have a .lrc file are skipped."
        start={backfillLyrics}
      />
      <MissingLyrics />
    </section>
  {/if}

  {#if activeTab === 'missing'}
    <section class="tab-content">
      <MissingFiles />
    </section>
  {/if}

  {#if activeTab === 'sync'}
    <section class="tab-content narrow">
      <p class="lede">
        Everything below is synchronized in a single pass on the global schedule configured here.
        Subscribe artists and playlists from their own pages for the quickest path — or add a link manually below.
      </p>

      <div class="section-head">
        <h2>Global schedule</h2>
        {#if settings}
          <div class="section-actions">
            <button class="btn-ghost btn-sm" disabled={runningAll} onclick={handleRunAll}>
              {#if runningAll}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Running…{:else}<i class="pxi pxi-play" aria-hidden="true"></i>Run now{/if}
            </button>
          </div>
        {/if}
      </div>

      {#if settingsError}
        <div class="callout callout-error" role="alert">
          <i class="pxi pxi-square-alert" aria-hidden="true"></i>
          <div class="callout-body"><span>{settingsError}</span></div>
        </div>
      {/if}
      {#if runAllMsg}
        <div class="callout callout-info" role="status">
          <i class="pxi pxi-refresh" aria-hidden="true"></i>
          <div class="callout-body"><span>{runAllMsg}</span></div>
        </div>
      {/if}

      {#if settingsLoading}
        <p class="status"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i> Loading…</p>
      {:else if settings}
        <form class="create-panel" onsubmit={handleSaveSettings}>
          <div class="create-row">
            <input
              class="input mono"
              type="text"
              placeholder="Cron expression (6 fields incl. seconds, e.g. '0 0 3 * * *' for daily at 3am)"
              bind:value={cronDraft}
              disabled={savingSettings}
              required
            />
            <Checkbox
              class="enabled-toggle"
              bind:checked={enabledDraft}
              disabled={savingSettings}
              label="Enabled"
            />
            <button type="submit" class="btn-accent" disabled={savingSettings || !cronDraft.trim()}>
              {#if savingSettings}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Saving…{:else}Save{/if}
            </button>
          </div>
          <dl class="schedule-data">
            <div><dt>Last run</dt><dd class="mono">{formatDate(settings.last_run)}</dd></div>
            <div><dt>Next run</dt><dd class="mono">{formatDate(settings.next_run)}</dd></div>
          </dl>
        </form>
      {/if}

      <div class="section-head">
        <h2>Add a link manually</h2>
      </div>
      <form class="create-panel" onsubmit={handleCreate}>
        <div class="field">
          <i class="pxi pxi-download field-icon" aria-hidden="true"></i>
          <input
            class="field-input"
            type="url"
            placeholder="Artist or playlist URL (Spotify, SoundCloud, YouTube…)"
            bind:value={newUrl}
            disabled={creating}
            required
          />
        </div>
        <div class="create-row">
          <input
            class="input"
            type="text"
            placeholder="Label (optional)"
            bind:value={newLabel}
            disabled={creating}
          />
          <button type="submit" class="btn-accent" disabled={creating || !newUrl.trim()}>
            {#if creating}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Adding{:else}<i class="pxi pxi-calendar" aria-hidden="true"></i>Add{/if}
          </button>
        </div>

        {#if createError}
          <p class="field-error">{createError}</p>
        {/if}
      </form>

      {#if triggerMsg}
        <div class="callout callout-info" role="status">
          <i class="pxi pxi-refresh" aria-hidden="true"></i>
          <div class="callout-body"><span>{triggerMsg}</span></div>
        </div>
      {/if}
      {#if syncError}
        <div class="callout callout-error" role="alert">
          <i class="pxi pxi-square-alert" aria-hidden="true"></i>
          <div class="callout-body"><span>{syncError}</span></div>
        </div>
      {/if}

      <div class="section-head">
        <h2>Subscriptions{#if !syncLoading}<span class="h-count mono">{schedules.length}</span>{/if}</h2>
      </div>

      {#if syncLoading}
        <ul class="schedule-list" aria-hidden="true">
          {#each { length: 3 } as _}
            <li class="schedule-row skeleton">
              <span class="sk sk-name"></span>
              <span class="sk sk-sub"></span>
            </li>
          {/each}
        </ul>
      {:else if schedules.length === 0}
        <div class="empty">
          <i class="pxi pxi-calendar" aria-hidden="true"></i>
          <p class="empty-title">No subscriptions yet</p>
          <p class="empty-hint">Subscribe an artist or playlist from its page, or add a link above.</p>
        </div>
      {:else}
        <ul class="schedule-list">
          {#each schedules as schedule (schedule.id)}
            <li class="schedule-row" class:paused={!schedule.enabled}>
              <div class="schedule-top">
                <div class="schedule-info">
                  <span class="schedule-label">
                    <span class="tag">{schedule.entity_type}</span>
                    {schedule.label ?? schedule.url ?? schedule.playlist_url}
                  </span>
                  {#if schedule.label}
                    <span class="schedule-url mono">{schedule.url ?? schedule.playlist_url}</span>
                  {/if}
                </div>
                <span class="tag" class:tag-success={schedule.enabled}>
                  {schedule.enabled ? 'Active' : 'Paused'}
                </span>
              </div>
              <dl class="schedule-data">
                <div><dt>Last run</dt><dd class="mono">{formatDate(schedule.last_run)}</dd></div>
              </dl>
              <div class="schedule-actions">
                <button class="btn-ghost btn-sm" onclick={() => toggleEnabled(schedule)}>
                  {#if schedule.enabled}<i class="pxi pxi-pause" aria-hidden="true"></i>Pause{:else}<i class="pxi pxi-play" aria-hidden="true"></i>Resume{/if}
                </button>
                <button class="btn-accent btn-sm" disabled={triggeringId === schedule.id} onclick={() => handleTrigger(schedule.id)}>
                  {#if triggeringId === schedule.id}
                    <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Syncing
                  {:else}
                    <i class="pxi pxi-refresh" aria-hidden="true"></i>Sync now
                  {/if}
                </button>
                <button class="btn-danger btn-sm" onclick={() => handleDelete(schedule.id)}>
                  <i class="pxi pxi-trash" aria-hidden="true"></i>Remove
                </button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#if activeTab === 'storage'}
    <section class="tab-content narrow">
      <div class="section-head">
        <h2>Library storage</h2>
        <div class="section-actions">
          <button class="btn-ghost btn-sm" onclick={loadStorage} disabled={storageLoading}>
            {#if storageLoading}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>{:else}<i class="pxi pxi-refresh" aria-hidden="true"></i>{/if}Refresh
          </button>
        </div>
      </div>

      {#if storageError}
        <div class="callout callout-error" role="alert">
          <i class="pxi pxi-square-alert" aria-hidden="true"></i>
          <div class="callout-body"><strong>Couldn't load storage statistics.</strong><span>{storageError}</span></div>
        </div>
      {/if}

      {#if storageLoading}
        <ul class="artists-list" aria-hidden="true">
          {#each { length: 5 } as _}
            <li class="artist-row skeleton">
              <span class="sk sk-name"></span>
              <span class="sk sk-bar"></span>
              <span class="sk sk-meta"></span>
            </li>
          {/each}
        </ul>
      {:else if stats}
        <dl class="storage-summary">
          <div class="summary-item">
            <dt>Library size</dt>
            <dd class="summary-value mono">{stats.total_formatted}</dd>
          </div>
          <div class="summary-item">
            <dt>Total bytes</dt>
            <dd class="mono">{stats.total_bytes.toLocaleString()}</dd>
          </div>
          <div class="summary-item">
            <dt>Artists</dt>
            <dd class="mono">{stats.artists.length}</dd>
          </div>
        </dl>

        {#if stats.artists.length === 0}
          <div class="empty">
            <i class="pxi pxi-database" aria-hidden="true"></i>
            <p class="empty-title">No storage data yet</p>
            <p class="empty-hint">Download some tracks and their footprint will show up here.</p>
          </div>
        {:else}
          <ul class="artists-list">
            {#each stats.artists as artist (artist.id)}
              <li class="artist-row">
                <span class="artist-name">{artist.name}</span>
                <div class="bar-track" title="{artist.name}: {artist.percent.toFixed(1)}% ({formatBytes(artist.bytes)})">
                  <div class="bar-fill" style="transform: scaleX({Math.max(artist.percent, 2) / 100})"></div>
                </div>
                <span class="artist-meta mono">
                  <span class="meta-pct">{artist.percent.toFixed(1)}%</span>
                  <span class="meta-size">{formatBytes(artist.bytes)}</span>
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </section>
  {/if}
</div>

<style>
  .tools-page {
    width: 100%;
    box-sizing: border-box;
    padding: var(--space-page);
    display: flex;
    flex-direction: column;
    gap: 24px;
  }

  .page-header {
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-start;
    gap: 6px;
    margin: 0;
  }
  .page-header h1 {
    font-size: 32px;
    line-height: 1.05;
  }
  .lede {
    margin: 0;
    max-width: 64ch;
    font-size: 14px;
    line-height: 1.5;
    color: var(--muted);
  }
  .page-header .lede { margin-top: 6px; }

  .tabs { margin-bottom: 0; }

  .tab-content {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }
  .tab-content.narrow { max-width: 880px; }

  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }
  h2 {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 0;
    font-size: 16px;
    line-height: 1.35;
  }
  .h-count {
    font-size: 12px;
    font-weight: 400;
    letter-spacing: 0;
    color: var(--muted-2);
  }
  .tab-content > .section-head:not(:first-child) { margin-top: 12px; }

  .create-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
  }
  .field { position: relative; }
  .field-icon {
    position: absolute;
    top: 50%;
    left: 12px;
    translate: 0 -50%;
    font-size: 16px;
    color: var(--muted-2);
    pointer-events: none;
    transition: color var(--motion-fast) var(--ease-out);
  }
  .field:focus-within .field-icon { color: var(--accent); }
  .field-input { padding-left: 38px; }
  .create-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .create-row .input { flex: 1; }
  .field-error {
    margin: 0;
    font-size: 13px;
    color: var(--error);
    overflow-wrap: anywhere;
  }

  .tag {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    min-height: 20px;
    padding: 0 6px;
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    color: var(--muted);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .tag-success {
    border-color: color-mix(in srgb, var(--success) 40%, transparent);
    background: color-mix(in srgb, var(--success) 12%, transparent);
    color: var(--success);
  }

  .storage-summary {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin: 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }
  .summary-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    padding: 14px 16px 14px 0;
  }
  .summary-item + .summary-item {
    padding-left: 16px;
    border-left: 1px solid var(--border-soft);
  }
  dt {
    font-size: 12px;
    color: var(--muted-2);
  }
  dd {
    margin: 0;
    font-size: 14px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .summary-value {
    font-size: 22px;
    font-weight: 500;
    line-height: 1.2;
    color: var(--text-bright);
  }

  .artists-list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--border);
  }
  .artist-row {
    display: grid;
    grid-template-columns: minmax(8rem, 1.2fr) 2fr auto;
    align-items: center;
    gap: 16px;
    min-height: 44px;
    padding: 8px 0;
    border-bottom: 1px solid var(--border-soft);
  }
  .artist-name {
    min-width: 0;
    font-size: 14px;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .bar-track {
    height: 4px;
    background: var(--surface-2);
    overflow: hidden;
  }
  .bar-fill {
    width: 100%;
    height: 100%;
    background: var(--live);
    transform-origin: left;
    transition: transform var(--motion-normal) var(--ease-out);
  }
  .artist-meta {
    display: flex;
    align-items: baseline;
    justify-content: flex-end;
    gap: 12px;
    font-size: 12px;
  }
  .meta-pct { color: var(--text); }
  .meta-size {
    min-width: 5.5rem;
    text-align: right;
    color: var(--muted-2);
  }

  .schedule-list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--border);
  }
  .schedule-row {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 0;
    border-bottom: 1px solid var(--border-soft);
  }
  .schedule-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }
  .schedule-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .schedule-label {
    font-size: 15px;
    font-weight: 500;
    color: var(--text-bright);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .schedule-row.paused .schedule-label { color: var(--muted); }
  .schedule-url {
    font-size: 12px;
    color: var(--muted-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .schedule-data {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 28px;
    margin: 0;
  }
  .schedule-data > div {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .schedule-data dd { font-size: 12px; }
  .schedule-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  :global(.enabled-toggle) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--text);
    white-space: nowrap;
    cursor: pointer;
  }

  .sk {
    height: 10px;
    border-radius: 2px;
    background: var(--surface-2);
    animation: sk-pulse 1.3s steps(4) infinite;
  }
  .sk-name { width: 60%; }
  .sk-bar { width: 100%; height: 4px; }
  .sk-meta { width: 4rem; justify-self: end; }
  .schedule-row.skeleton { gap: 8px; }
  .schedule-row.skeleton .sk-name { width: 40%; }
  .schedule-row.skeleton .sk-sub { width: 25%; height: 8px; }
  @keyframes sk-pulse {
    50% { opacity: 0.45; }
  }

  @media (prefers-reduced-motion: reduce) {
    .sk { animation: none; }
    .bar-fill { transition: none; }
  }

  @media (max-width: 860px), (hover: none) and (pointer: coarse) {
    .page-header h1 { font-size: 28px; }
    .tab { flex-shrink: 0; }
    .create-panel { padding: 12px; }
    .create-row { flex-direction: column; align-items: stretch; }
    .create-row .input { flex: 0 0 auto; width: 100%; }
    .schedule-top { flex-wrap: wrap; gap: 8px; }
    .schedule-info { flex: 1 1 12rem; }
    .schedule-data { flex-direction: column; }
    .schedule-data dt { min-width: 4.5rem; }
    .schedule-actions > button { flex: 1 1 auto; }
    .storage-summary { grid-template-columns: 1fr 1fr; }
    .summary-item:first-child {
      grid-column: 1 / -1;
      border-bottom: 1px solid var(--border-soft);
    }
    .summary-item:nth-child(2) { padding-left: 0; border-left: 0; }
    .artist-row {
      grid-template-columns: minmax(0, 1fr) auto;
      grid-template-areas:
        "name meta"
        "bar bar";
      row-gap: 8px;
    }
    .artist-name { grid-area: name; }
    .bar-track, .sk-bar { grid-area: bar; }
    .artist-meta, .sk-meta { grid-area: meta; }
    .sk-name { grid-area: name; }
  }
</style>
