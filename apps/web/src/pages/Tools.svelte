<script lang="ts">
  import BackfillPanel from '../lib/BackfillPanel.svelte';
  import MissingFiles from '../lib/MissingFiles.svelte';
  import MissingLyrics from '../lib/MissingLyrics.svelte';
  import { runNavigation } from '../lib/navigation-motion';
  import { embedArtwork, backfillFingerprints, backfillLyrics } from '../lib/api';

  type Tab = 'artwork' | 'fingerprints' | 'lyrics' | 'missing';

  let {
    initialTab = 'artwork',
  }: {
    initialTab?: Tab;
  } = $props();

  let activeTab: Tab = $state(initialTab);

  function switchTab(tab: Tab) {
    if (tab === activeTab) return;
    void runNavigation(() => { activeTab = tab; });
  }
</script>

<div class="tools-page">
  <header class="page-header">
    <h1>Tools</h1>
    <p class="lede">
      Library maintenance and one-shot backfill tasks.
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
</style>
