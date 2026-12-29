<script lang="ts">
  import { onMount } from 'svelte';
  import { confirmAction } from '../lib/confirmDialog.svelte';
  import Select from '../lib/Select.svelte';
  import {
    getDuplicateGroups,
    getIgnoredDuplicates,
    getRemoteReferenceAudit,
    getStructuralFindings,
    startRemoteReferenceAudit,
    ignoreDuplicatePair,
    mergeAlbums,
    mergeArtists,
    mergeTracks,
    applyRemoteAuditName,
    dismissRemoteAuditResult,
    deleteAuditedReference,
    restoreIgnoredDuplicate,
    batchFetchAlbumCovers,
    batchFetchArtistIcons,
    cleanupOrphans,
    getAiCleanupLog,
    getOrphans,
    getPlaylistConsistencyIssues,
    renumberPlaylist,
  } from '../lib/api';
  import type {
    DedupIgnoreDto,
    DuplicateEntityType,
    DuplicateGroupDto,
    ReferenceAuditViewDto,
    StructuralFindingDto,
    AiCleanupLogDto,
    OrphanedEntityDto,
    PlaylistConsistencyIssueDto,
  } from '../lib/types';

  type Section = 'duplicates' | 'references' | 'cleanup';
  type ReferenceTab = 'structural' | 'remote';
  type RemoteStatusFilter = ReferenceAuditViewDto['status'] | 'all';
  const entityTabs: { value: DuplicateEntityType; label: string }[] = [
    { value: 'artists', label: 'Artists' },
    { value: 'albums', label: 'Albums' },
    { value: 'tracks', label: 'Tracks' },
  ];

  let section: Section = $state('duplicates');
  let referenceTab: ReferenceTab = $state('structural');
  let entityType: DuplicateEntityType = $state('artists');
  let groups: DuplicateGroupDto[] = $state([]);
  let ignored: DedupIgnoreDto[] = $state([]);
  let findings: StructuralFindingDto[] = $state([]);
  let remoteResults: ReferenceAuditViewDto[] = $state([]);
  let loading = $state(false);
  let findingsLoading = $state(false);
  let remoteLoading = $state(false);
  let remoteStarting = $state(false);
  let error: string | null = $state(null);
  let findingError: string | null = $state(null);
  let remoteError: string | null = $state(null);
  let remoteTaskId: number | null = $state(null);
  let remoteStatusFilter: RemoteStatusFilter = $state('mismatch');
  let remoteSearch = $state('');
  let remotePlatformFilter = $state('all');
  let remoteEntityFilter: 'all' | 'artist' | 'album' | 'track' = $state('all');
  let operationError: string | null = $state(null);
  let orphans: OrphanedEntityDto[] = $state([]);
  let playlistIssues: PlaylistConsistencyIssueDto[] = $state([]);
  let cleanupLog: AiCleanupLogDto[] = $state([]);
  let cleanupLoading = $state(false);
  let cleanupError: string | null = $state(null);
  let cleanupMessage: string | null = $state(null);
  let cleanupWorking = $state(false);
  let iconsFetching = $state(false);
  let coversFetching = $state(false);
  let activeGroup = $state<string | null>(null);
  let targetByGroup: Record<string, number> = $state({});
  let duplicateRequestId = 0;
  let findingRequestId = 0;

  const kindLabels: Record<StructuralFindingDto['kind'], string> = {
    conflicting_reference: 'Conflicting reference',
    multiple_platform_references: 'Multiple platform references',
    platform_url_mismatch: 'Platform / URL mismatch',
    track_missing_source_reference: 'Missing Source reference',
  };

  function groupKey(group: DuplicateGroupDto): string {
    return `${group.entity_type}:${group.candidates.map(candidate => candidate.id).sort((a, b) => a - b).join(',')}`;
  }

  function chosenTarget(group: DuplicateGroupDto): number {
    return targetByGroup[groupKey(group)] ?? group.suggested_target_id;
  }

  function chooseTarget(group: DuplicateGroupDto, targetId: number) {
    targetByGroup = { ...targetByGroup, [groupKey(group)]: targetId };
  }

  function addIgnoredPairs(type: DuplicateGroupDto['entity_type'], pairs: [number, number][]) {
    const existing = new Set(ignored.map(pair => `${pair.entity_type}:${pair.id_a}:${pair.id_b}`));
    const additions: DedupIgnoreDto[] = [];
    for (const [left, right] of pairs) {
      const idA = Math.min(left, right);
      const idB = Math.max(left, right);
      const key = `${type}:${idA}:${idB}`;
      if (!existing.has(key)) {
        existing.add(key);
        additions.push({ entity_type: type, id_a: idA, id_b: idB });
      }
    }
    ignored = [...ignored, ...additions];
  }

  async function loadDuplicates() {
    const requestId = ++duplicateRequestId;
    const requestedType = entityType;
    loading = true;
    error = null;
    try {
      const [nextGroups, nextIgnored] = await Promise.all([
        getDuplicateGroups(requestedType),
        getIgnoredDuplicates(requestedType),
      ]);
      if (requestId !== duplicateRequestId || requestedType !== entityType) return;
      groups = nextGroups;
      ignored = nextIgnored;
      targetByGroup = {};
    } catch (e) {
      if (requestId !== duplicateRequestId || requestedType !== entityType) return;
      error = e instanceof Error ? e.message : String(e);
    } finally {
      if (requestId === duplicateRequestId) loading = false;
    }
  }

  async function loadFindings() {
    const requestId = ++findingRequestId;
    findingsLoading = true;
    findingError = null;
    try {
      const nextFindings = await getStructuralFindings();
      if (requestId !== findingRequestId) return;
      findings = nextFindings;
    } catch (e) {
      if (requestId !== findingRequestId) return;
      findingError = e instanceof Error ? e.message : String(e);
    } finally {
      if (requestId === findingRequestId) findingsLoading = false;
    }
  }

  async function loadRemoteResults() {
    remoteLoading = true;
    remoteError = null;
    try {
      remoteResults = await getRemoteReferenceAudit();
    } catch (e) {
      remoteError = e instanceof Error ? e.message : String(e);
    } finally {
      remoteLoading = false;
    }
  }

  async function selectReferenceTab(next: ReferenceTab) {
    referenceTab = next;
    if (next === 'remote') await loadRemoteResults();
    else await loadFindings();
  }

  async function loadCleanup() {
    cleanupLoading = true;
    cleanupError = null;
    try {
      [orphans, playlistIssues, cleanupLog] = await Promise.all([
        getOrphans(), getPlaylistConsistencyIssues(), getAiCleanupLog(),
      ]);
    } catch (e) {
      cleanupError = e instanceof Error ? e.message : String(e);
    } finally {
      cleanupLoading = false;
    }
  }

  async function selectSection(next: Section) {
    section = next;
    if (next === 'cleanup') await loadCleanup();
    else if (next === 'references') await selectReferenceTab(referenceTab);
  }

  async function removeOrphans() {
    if (orphans.length === 0 || !await confirmAction({ title: 'Delete orphaned records', message: `Delete ${orphans.length} orphaned artist/album record(s)? This cannot be undone.`, confirmLabel: 'Delete', danger: true })) return;
    cleanupWorking = true;
    cleanupError = null;
    try {
      const result = await cleanupOrphans();
      cleanupMessage = `Deleted ${result.artists_deleted} artist(s) and ${result.albums_deleted} album(s).`;
      await loadCleanup();
    } catch (e) {
      cleanupError = e instanceof Error ? e.message : String(e);
    } finally {
      cleanupWorking = false;
    }
  }

  async function fixPlaylist(issue: PlaylistConsistencyIssueDto) {
    cleanupWorking = true;
    cleanupError = null;
    try {
      await renumberPlaylist(issue.playlist_id);
      cleanupMessage = `Renumbered “${issue.playlist_name}”.`;
      await loadCleanup();
    } catch (e) {
      cleanupError = e instanceof Error ? e.message : String(e);
    } finally {
      cleanupWorking = false;
    }
  }

  async function fetchImages(kind: 'icons' | 'covers') {
    if (kind === 'icons') iconsFetching = true;
    else coversFetching = true;
    cleanupError = null;
    try {
      const result = kind === 'icons' ? await batchFetchArtistIcons() : await batchFetchAlbumCovers();
      cleanupMessage = `${result.count} fetched · ${result.skipped} not found.`;
    } catch (e) {
      cleanupError = e instanceof Error ? e.message : String(e);
    } finally {
      if (kind === 'icons') iconsFetching = false;
      else coversFetching = false;
    }
  }

  async function runRemoteAudit() {
    remoteStarting = true;
    remoteError = null;
    try {
      const task = await startRemoteReferenceAudit();
      remoteTaskId = task.task_id;
      await loadRemoteResults();
    } catch (e) {
      remoteError = e instanceof Error ? e.message : String(e);
    } finally {
      remoteStarting = false;
    }
  }

  async function applyRemoteName(result: ReferenceAuditViewDto) {
    if (!result.remote_name || !await confirmAction({ title: 'Apply remote name', message: `Apply "${result.remote_name}" to "${result.local_name}"?`, confirmLabel: 'Apply' })) return;
    try {
      await applyRemoteAuditName(result.id);
      await loadRemoteResults();
    } catch (e) {
      remoteError = e instanceof Error ? e.message : String(e);
    }
  }

  async function dismissRemoteResult(result: ReferenceAuditViewDto) {
    try {
      await dismissRemoteAuditResult(result.id);
      await loadRemoteResults();
    } catch (e) {
      remoteError = e instanceof Error ? e.message : String(e);
    }
  }

  async function removeAuditedReference(result: ReferenceAuditViewDto) {
    if (!await confirmAction({ title: 'Delete reference', message: `Delete the ${result.platform ?? 'unknown platform'} reference from "${result.local_name}"? This cannot be undone.`, confirmLabel: 'Delete', danger: true })) return;
    try {
      await deleteAuditedReference(result.id);
      await loadRemoteResults();
    } catch (e) {
      remoteError = e instanceof Error ? e.message : String(e);
    }
  }

  function auditStatusLabel(status: ReferenceAuditViewDto['status']): string {
    return {
      ok: 'Matches',
      mismatch: 'Name mismatch',
      unreachable: 'Unreachable',
      unsupported: 'Unsupported',
      dismissed: 'Dismissed',
      missing: 'Missing metadata',
    }[status] ?? status;
  }

  let remoteIssues = $derived(remoteResults.filter(result => result.status === 'mismatch'));
  let remoteMatchesCount = $derived(remoteResults.filter(result => result.status === 'ok').length);
  let remoteDismissedCount = $derived(remoteResults.filter(result => result.status === 'dismissed').length);
  let remoteUnreachableCount = $derived(remoteResults.filter(result => result.status === 'unreachable').length);
  let remoteUnsupportedCount = $derived(remoteResults.filter(result => result.status === 'unsupported').length);
  let remoteMissingCount = $derived(remoteResults.filter(result => result.status === 'missing').length);
  let remoteVisibleResults = $derived.by(() => {
    const search = remoteSearch.trim().toLowerCase();
    return remoteResults
      .filter(result => remoteStatusFilter === 'all' || result.status === remoteStatusFilter)
      .filter(result => remotePlatformFilter === 'all' || result.platform === remotePlatformFilter)
      .filter(result => remoteEntityFilter === 'all' || result.entity_type === remoteEntityFilter)
      .filter(result => {
        if (!search) return true;
        return [result.local_name, result.remote_name, result.external_id, result.external_url]
          .some(value => value?.toLowerCase().includes(search));
      })
      .sort((a, b) => {
        const scoreA = a.similarity_score ?? Number.POSITIVE_INFINITY;
        const scoreB = b.similarity_score ?? Number.POSITIVE_INFINITY;
        return scoreA - scoreB || a.local_name.localeCompare(b.local_name);
      });
  });

  async function selectEntityType(next: DuplicateEntityType) {
    entityType = next;
    await loadDuplicates();
  }

  async function mergeGroup(group: DuplicateGroupDto) {
    const targetId = chosenTarget(group);
    const sourceIds = group.candidates.map(candidate => candidate.id).filter(id => id !== targetId);
    const target = group.candidates.find(candidate => candidate.id === targetId);
    const sources = group.candidates.filter(candidate => candidate.id !== targetId);
    if (!target || sourceIds.length === 0) return;
    const qualityNote = group.entity_type === 'track'
      ? '\n\nThe recording selected by Soundome’s existing quality comparator and its metadata will be kept; the selected row ID will survive.'
      : '';
    if (!await confirmAction({ title: 'Merge duplicates', message: `Merge ${sources.map(candidate => `"${candidate.name}"`).join(', ')} into "${target.name}"?${qualityNote}\n\nThis cannot be undone.`, confirmLabel: 'Merge', danger: true })) return;

    const key = groupKey(group);
    activeGroup = key;
    operationError = null;
    try {
      if (group.entity_type === 'artist') await mergeArtists(sourceIds, targetId);
      else if (group.entity_type === 'album') await mergeAlbums(sourceIds, targetId);
      else await mergeTracks(sourceIds, targetId);
      // Keep the current queue stable after a merge. The user can explicitly
      // request a fresh analysis with Re-scan when ready.
      groups = groups.filter(candidateGroup => groupKey(candidateGroup) !== key);
      ignored = ignored.filter(pair => !sourceIds.includes(pair.id_a) && !sourceIds.includes(pair.id_b));
      targetByGroup = {};
    } catch (e) {
      operationError = e instanceof Error ? e.message : String(e);
    } finally {
      activeGroup = null;
    }
  }

  async function ignoreGroup(group: DuplicateGroupDto) {
    const requestedType = entityType;
    const pairs: [number, number][] = [];
    for (let i = 0; i < group.candidates.length; i++) {
      for (let j = i + 1; j < group.candidates.length; j++) {
        pairs.push([group.candidates[i].id, group.candidates[j].id]);
      }
    }
    const names = group.candidates.map(candidate => `"${candidate.name}"`).join(', ');
    if (!await confirmAction({ title: 'Not a duplicate', message: `Mark every pair in this group as not a duplicate?\n\n${names}\n\nYou can undo this later in the ignored-pairs list.`, confirmLabel: 'Mark not a duplicate' })) return;

    const key = groupKey(group);
    activeGroup = key;
    operationError = null;
    try {
      for (const [idA, idB] of pairs) {
        await ignoreDuplicatePair(requestedType, idA, idB);
      }
      addIgnoredPairs(group.entity_type, pairs);
      groups = groups.filter(candidateGroup => groupKey(candidateGroup) !== key);
    } catch (e) {
      operationError = e instanceof Error ? e.message : String(e);
    } finally {
      activeGroup = null;
    }
  }

  async function excludeCandidate(group: DuplicateGroupDto, excludedId: number) {
    const requestedType = entityType;
    const excluded = group.candidates.find(candidate => candidate.id === excludedId);
    const otherCandidates = group.candidates.filter(candidate => candidate.id !== excludedId);
    if (!excluded || otherCandidates.length < 2) return;
    if (!await confirmAction({ title: 'Exclude from group', message: `Remove "${excluded.name}" from this group?\n\nSoundome will persistently mark it as unrelated to each of the other ${otherCandidates.length} items. It can still be suggested with different entities later.`, confirmLabel: 'Exclude' })) return;

    const key = groupKey(group);
    activeGroup = key;
    operationError = null;
    try {
      const pairs = otherCandidates.map(candidate => [excludedId, candidate.id] as [number, number]);
      for (const [idA, idB] of pairs) {
        await ignoreDuplicatePair(requestedType, idA, idB);
      }
      addIgnoredPairs(group.entity_type, pairs);
      const remaining = group.candidates.filter(candidate => candidate.id !== excludedId);
      const updatedGroups: DuplicateGroupDto[] = [];
      for (const candidateGroup of groups) {
        if (groupKey(candidateGroup) !== key) {
          updatedGroups.push(candidateGroup);
        } else if (remaining.length > 1) {
          const suggestedTargetId = remaining.some(candidate => candidate.id === group.suggested_target_id)
            ? group.suggested_target_id
            : remaining[0].id;
          updatedGroups.push({ ...group, candidates: remaining, suggested_target_id: suggestedTargetId });
        }
      }
      groups = updatedGroups;
      targetByGroup = {};
    } catch (e) {
      operationError = e instanceof Error ? e.message : String(e);
    } finally {
      activeGroup = null;
    }
  }

  async function undoIgnore(pair: DedupIgnoreDto) {
    const requestedType = entityType;
    operationError = null;
    try {
      await restoreIgnoredDuplicate(requestedType, pair.id_a, pair.id_b);
      ignored = ignored.filter(existing =>
        !(existing.entity_type === pair.entity_type
          && existing.id_a === pair.id_a
          && existing.id_b === pair.id_b)
      );
    } catch (e) {
      operationError = e instanceof Error ? e.message : String(e);
    }
  }

  function formatDuration(seconds: number | null): string | null {
    if (seconds == null) return null;
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
  }

  function formatQualityValue(value: number | null): string | null {
    return value == null ? null : `quality metric ${value}`;
  }

  let pageMeta = $derived.by(() => {
    if (section === 'duplicates') {
      if (loading) return `Scanning ${entityType}…`;
      return `${groups.length} ${entityType} group${groups.length !== 1 ? 's' : ''} · ${ignored.length} ignored`;
    }
    if (section === 'references') {
      if (referenceTab === 'structural') {
        if (findingsLoading) return 'Scanning structural references…';
        return `${findings.length} structural finding${findings.length !== 1 ? 's' : ''}`;
      }
      if (remoteLoading) return 'Loading remote audit…';
      return `${remoteResults.length} audited · ${remoteIssues.length} mismatch${remoteIssues.length !== 1 ? 'es' : ''}`;
    }
    if (cleanupLoading) return 'Loading cleanup status…';
    return `${orphans.length} orphan${orphans.length !== 1 ? 's' : ''} · ${playlistIssues.length} playlist issue${playlistIssues.length !== 1 ? 's' : ''}`;
  });

  onMount(() => {
    void loadDuplicates();
  });
</script>

<div class="dq-page">
  <header class="page-head">
    <div class="header-text">
      <h1>Data Quality</h1>
      <p class="page-meta">{pageMeta}</p>
      <p class="lede">Review duplicate suggestions, audit references, and clean up orphaned records.</p>
    </div>
  </header>

  <div class="tabs" role="tablist" aria-label="Data quality sections">
    <button
      role="tab"
      class="tab"
      class:active={section === 'duplicates'}
      aria-selected={section === 'duplicates'}
      onclick={() => selectSection('duplicates')}
    >
      Duplicates
      {#if groups.length > 0}
        <span class="tab-count">{groups.length}</span>
      {/if}
    </button>
    <button
      role="tab"
      class="tab"
      class:active={section === 'references'}
      aria-selected={section === 'references'}
      onclick={() => selectSection('references')}
    >
      Reference audit
      {#if findings.length > 0 || remoteIssues.length > 0}
        <span class="tab-count tab-count--warning">{findings.length + remoteIssues.length}</span>
      {/if}
    </button>
    <button
      role="tab"
      class="tab"
      class:active={section === 'cleanup'}
      aria-selected={section === 'cleanup'}
      onclick={() => selectSection('cleanup')}
    >
      Cleanup
      {#if orphans.length + playlistIssues.length > 0}
        <span class="tab-count">{orphans.length + playlistIssues.length}</span>
      {/if}
    </button>
  </div>

  {#if section === 'duplicates'}
    <div class="toolbar">
      <div class="filter-group" role="group" aria-label="Duplicate entity type">
        {#each entityTabs as tab (tab.value)}
          <button
            class="filter-btn"
            class:active={entityType === tab.value}
            aria-pressed={entityType === tab.value}
            onclick={() => selectEntityType(tab.value)}
          >
            {tab.label}
          </button>
        {/each}
      </div>
      <span class="count">{groups.length} group{groups.length !== 1 ? 's' : ''}</span>
      <button class="btn-secondary btn-sm" onclick={loadDuplicates} disabled={loading}>
        {#if loading}
          <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Scanning…
        {:else}
          <i class="pxi pxi-refresh" aria-hidden="true"></i>Re-scan
        {/if}
      </button>
    </div>

    {#if operationError}
      <div class="callout callout-error" role="alert">
        <i class="pxi pxi-square-alert" aria-hidden="true"></i>
        <div class="callout-body">
          <strong>Operation failed</strong>
          <span>{operationError}</span>
        </div>
      </div>
    {/if}

    {#if error}
      <div class="callout callout-error" role="alert">
        <i class="pxi pxi-square-alert" aria-hidden="true"></i>
        <div class="callout-body">
          <strong>Couldn't load duplicate suggestions</strong>
          <span>{error}</span>
        </div>
      </div>
    {:else if loading}
      <ul class="skeleton-list" aria-hidden="true">
        {#each { length: 3 } as _}
          <li class="skeleton-card">
            <div class="sk sk-head"></div>
            <div class="sk-grid">
              <div class="sk sk-box"></div>
              <div class="sk sk-box"></div>
            </div>
          </li>
        {/each}
      </ul>
    {:else if groups.length === 0}
      <div class="empty">
        <i class="pxi pxi-check" aria-hidden="true"></i>
        <p class="empty-title">No duplicates found</p>
        <p class="empty-hint">No duplicate suggestions found for {entityType}.</p>
      </div>
    {:else}
      <p class="tab-hint">
        Groups use Soundome's similarity models. The suggested keep-target has the most linked tracks, then references, then the cleanest name.
      </p>
      <div class="group-list">
        {#each groups as group (groupKey(group))}
          {@const key = groupKey(group)}
          {@const targetId = chosenTarget(group)}
          <article class="group-card">
            <header class="group-header">
              <div class="group-title-wrap">
                <h2 class="group-title">{group.candidates.length} similar {group.entity_type}s</h2>
                <span class="group-subtitle">Choose the record to keep, or mark the group as unrelated.</span>
              </div>
              <span class="suggested-tag mono">Suggested #{group.suggested_target_id}</span>
            </header>

            <div class="candidate-grid">
              {#each group.candidates as candidate (candidate.id)}
                <section class="candidate" class:target={targetId === candidate.id}>
                  <div class="candidate-heading">
                    <div class="candidate-ident">
                      <div class="candidate-name">{candidate.name}</div>
                      <div class="candidate-id mono">#{candidate.id}</div>
                    </div>
                    <label class="target-choice" class:selected={targetId === candidate.id}>
                      <input
                        type="radio"
                        name={key}
                        checked={targetId === candidate.id}
                        onchange={() => chooseTarget(group, candidate.id)}
                      />
                      <span>Keep</span>
                    </label>
                  </div>

                  {#if candidate.artists.length > 0}
                    <div class="candidate-meta">Artists: {candidate.artists.join(', ')}</div>
                  {/if}
                  {#if candidate.album_title}
                    <div class="candidate-meta">Album: {candidate.album_title}</div>
                  {/if}
                  <div class="candidate-meta mono">
                    {#if candidate.track_count > 0}{candidate.track_count} track{candidate.track_count !== 1 ? 's' : ''}{/if}
                    {#if candidate.album_count > 0}{candidate.track_count > 0 ? ' · ' : ''}{candidate.album_count} album{candidate.album_count !== 1 ? 's' : ''}{/if}
                    {#if candidate.date}{(candidate.track_count > 0 || candidate.album_count > 0) ? ' · ' : ''}{candidate.date.slice(0, 4)}{/if}
                    {#if formatDuration(candidate.duration)} · {formatDuration(candidate.duration)}{/if}
                    {#if formatQualityValue(candidate.quality_value)} · {formatQualityValue(candidate.quality_value)}{/if}
                    {(candidate.track_count > 0 || candidate.album_count > 0 || candidate.date || formatDuration(candidate.duration) || formatQualityValue(candidate.quality_value)) ? ' · ' : ''}{candidate.reference_count} reference{candidate.reference_count !== 1 ? 's' : ''}
                  </div>

                  {#if candidate.references.length > 0}
                    <div class="reference-links">
                      {#each candidate.references as reference, index (reference.id ?? `${reference.platform}-${index}`)}
                        {#if reference.external_url}
                          <a class="ref-chip" href={reference.external_url} target="_blank" rel="noreferrer">
                            <span>{reference.platform} · {reference.ref_type}</span>
                            <i class="pxi pxi-external-link" aria-hidden="true"></i>
                          </a>
                        {:else}
                          <span class="ref-chip muted">{reference.platform} · {reference.ref_type}</span>
                        {/if}
                      {/each}
                    </div>
                  {/if}

                  {#if group.candidates.length > 2}
                    <div class="candidate-footer">
                      <button
                        class="btn-ghost btn-sm"
                        onclick={() => excludeCandidate(group, candidate.id)}
                        disabled={activeGroup === key}
                        title="Persistently exclude this item from the current group"
                      >
                        <i class="pxi pxi-close" aria-hidden="true"></i>Exclude from group
                      </button>
                    </div>
                  {/if}
                </section>
              {/each}
            </div>

            <footer class="group-actions">
              <button class="btn-secondary btn-sm" onclick={() => ignoreGroup(group)} disabled={activeGroup === key}>
                Not a duplicate
              </button>
              <button class="btn-primary btn-sm" onclick={() => mergeGroup(group)} disabled={activeGroup === key}>
                {#if activeGroup === key}
                  <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Working…
                {:else}
                  Merge into #{targetId}
                {/if}
              </button>
            </footer>
          </article>
        {/each}
      </div>
    {/if}

    <details class="ignored-list">
      <summary class="ignored-summary">
        <i class="pxi pxi-chevron-right" aria-hidden="true"></i>
        <span>Ignored pairs</span>
        <span class="mono ignored-count">{ignored.length}</span>
      </summary>
      {#if ignored.length === 0}
        <p class="ignored-empty">No pairs ignored.</p>
      {:else}
        <ul class="detail-list">
          {#each ignored as pair (pair.id_a + ':' + pair.id_b)}
            <li class="detail-row">
              <span class="mono">{pair.entity_type} #{pair.id_a} ↔ #{pair.id_b}</span>
              <button class="btn-ghost btn-sm" onclick={() => undoIgnore(pair)}>
                <i class="pxi pxi-undo" aria-hidden="true"></i>Undo
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </details>
  {:else if section === 'references'}
    <div class="toolbar">
      <div class="filter-group" role="group" aria-label="Reference audit mode">
        <button
          class="filter-btn"
          class:active={referenceTab === 'structural'}
          aria-pressed={referenceTab === 'structural'}
          onclick={() => selectReferenceTab('structural')}
        >
          Structural
        </button>
        <button
          class="filter-btn"
          class:active={referenceTab === 'remote'}
          aria-pressed={referenceTab === 'remote'}
          onclick={() => selectReferenceTab('remote')}
        >
          Remote
        </button>
      </div>

      {#if referenceTab === 'structural'}
        <span class="count">{findings.length} finding{findings.length !== 1 ? 's' : ''}</span>
        <button class="btn-secondary btn-sm" onclick={loadFindings} disabled={findingsLoading}>
          {#if findingsLoading}
            <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Scanning…
          {:else}
            <i class="pxi pxi-refresh" aria-hidden="true"></i>Re-scan
          {/if}
        </button>
      {:else}
        <span class="count">{remoteVisibleResults.length} / {remoteResults.length} shown</span>
        <div class="toolbar-buttons">
          <button class="btn-secondary btn-sm" onclick={loadRemoteResults} disabled={remoteLoading}>
            {#if remoteLoading}
              <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Refreshing…
            {:else}
              <i class="pxi pxi-refresh" aria-hidden="true"></i>Refresh
            {/if}
          </button>
          <button class="btn-primary btn-sm" onclick={runRemoteAudit} disabled={remoteStarting}>
            {#if remoteStarting}
              <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Starting…
            {:else}
              <i class="pxi pxi-play" aria-hidden="true"></i>Run remote audit
            {/if}
          </button>
        </div>
      {/if}
    </div>

    {#if referenceTab === 'structural'}
      <p class="tab-hint">Structural checks only — no network calls.</p>

      {#if findingError}
        <div class="callout callout-error" role="alert">
          <i class="pxi pxi-square-alert" aria-hidden="true"></i>
          <div class="callout-body">
            <strong>Structural scan failed</strong>
            <span>{findingError}</span>
          </div>
        </div>
      {:else if findingsLoading}
        <ul class="skeleton-list" aria-hidden="true">
          {#each { length: 3 } as _}
            <li class="skeleton-card">
              <div class="sk sk-head"></div>
              <div class="sk sk-sub"></div>
            </li>
          {/each}
        </ul>
      {:else if findings.length === 0}
        <div class="empty">
          <i class="pxi pxi-check" aria-hidden="true"></i>
          <p class="empty-title">No structural anomalies</p>
          <p class="empty-hint">Your reference data looks consistent.</p>
        </div>
      {:else}
        <div class="findings">
          {#each findings as finding, i (i)}
            <article class="finding-card kind-{finding.kind}">
              <div class="finding-header">
                <span class="status-tag kind-tag-{finding.kind}">{kindLabels[finding.kind]}</span>
                {#if finding.platform}
                  <span class="meta-chip">{finding.platform}</span>
                {/if}
              </div>
              <p class="finding-message">{finding.message}</p>
              {#if finding.entities.length > 0}
                <div class="finding-entities">
                  {#each finding.entities as entity (entity.entity_type + entity.id)}
                    <span class="entity-chip mono">{entity.entity_type} #{entity.id} — {entity.name}</span>
                  {/each}
                </div>
              {/if}
            </article>
          {/each}
        </div>
      {/if}
    {:else}
      <p class="tab-hint">
        Sends manual requests to supported providers. Results are cached; this view never starts an audit automatically.
      </p>

      {#if remoteTaskId != null}
        <div class="callout callout-info" role="status">
          <i class="pxi pxi-clock" aria-hidden="true"></i>
          <div class="callout-body">
            <strong>Remote audit queued</strong>
            <span>Task <span class="mono">#{remoteTaskId}</span> is running. Track its progress on the Activity page, then refresh these results.</span>
          </div>
        </div>
      {/if}

      <div class="filter-group" role="group" aria-label="Filter by audit status">
        <button class="filter-btn" class:active={remoteStatusFilter === 'mismatch'} onclick={() => { remoteStatusFilter = 'mismatch'; }}>
          Mismatch
          {#if remoteIssues.length > 0}<span class="mini-badge">{remoteIssues.length}</span>{/if}
        </button>
        <button class="filter-btn" class:active={remoteStatusFilter === 'unreachable'} onclick={() => { remoteStatusFilter = 'unreachable'; }}>
          Unreachable <span class="chip-count">{remoteUnreachableCount}</span>
        </button>
        <button class="filter-btn" class:active={remoteStatusFilter === 'unsupported'} onclick={() => { remoteStatusFilter = 'unsupported'; }}>
          Unsupported <span class="chip-count">{remoteUnsupportedCount}</span>
        </button>
        <button class="filter-btn" class:active={remoteStatusFilter === 'missing'} onclick={() => { remoteStatusFilter = 'missing'; }}>
          Missing <span class="chip-count">{remoteMissingCount}</span>
        </button>
        <button class="filter-btn" class:active={remoteStatusFilter === 'ok'} onclick={() => { remoteStatusFilter = 'ok'; }}>
          Matches <span class="chip-count">{remoteMatchesCount}</span>
        </button>
        <button class="filter-btn" class:active={remoteStatusFilter === 'dismissed'} onclick={() => { remoteStatusFilter = 'dismissed'; }}>
          Dismissed <span class="chip-count">{remoteDismissedCount}</span>
        </button>
        <button class="filter-btn" class:active={remoteStatusFilter === 'all'} onclick={() => { remoteStatusFilter = 'all'; }}>
          All <span class="chip-count">{remoteResults.length}</span>
        </button>
      </div>

      <div class="remote-filters">
        <div class="search-field">
          <i class="pxi pxi-search field-icon" aria-hidden="true"></i>
          <input
            type="text"
            class="remote-search"
            placeholder="Search local name, remote name, URL or ID…"
            bind:value={remoteSearch}
            autocomplete="off"
            spellcheck="false"
            aria-label="Search remote audit results"
          />
        </div>
        <Select
          ariaLabel="Filter by platform"
          bind:value={remotePlatformFilter}
          active={remotePlatformFilter !== 'all'}
          options={[
            { value: 'all', label: 'All platforms' },
            ...[...new Set(remoteResults.map(result => result.platform).filter((platform): platform is string => platform != null))]
              .sort()
              .map(platform => ({ value: platform, label: platform })),
          ]}
        />
        <Select
          ariaLabel="Filter by item type"
          bind:value={remoteEntityFilter}
          active={remoteEntityFilter !== 'all'}
          options={[
            { value: 'all', label: 'All item types' },
            { value: 'artist', label: 'Artists' },
            { value: 'album', label: 'Albums' },
            { value: 'track', label: 'Tracks' },
          ]}
        />
      </div>

      {#if remoteError}
        <div class="callout callout-error" role="alert">
          <i class="pxi pxi-square-alert" aria-hidden="true"></i>
          <div class="callout-body">
            <strong>Remote audit error</strong>
            <span>{remoteError}</span>
          </div>
        </div>
      {:else if remoteLoading}
        <ul class="skeleton-list" aria-hidden="true">
          {#each { length: 3 } as _}
            <li class="skeleton-card">
              <div class="sk sk-head"></div>
              <div class="sk sk-sub"></div>
            </li>
          {/each}
        </ul>
      {:else if remoteResults.length === 0}
        <div class="empty">
          <i class="pxi pxi-link" aria-hidden="true"></i>
          <p class="empty-title">No remote audit results yet</p>
          <p class="empty-hint">Use “Run remote audit” to query supported providers and inspect reference matches.</p>
        </div>
      {:else if remoteVisibleResults.length === 0}
        <div class="empty">
          <i class="pxi pxi-filter" aria-hidden="true"></i>
          <p class="empty-title">No matching results</p>
          <p class="empty-hint">No remote audit result matches the current filters.</p>
        </div>
      {:else}
        <div class="findings">
          {#each remoteVisibleResults as result (result.id)}
            <article class="finding-card remote-result status-{result.status}">
              <div class="finding-header">
                <span class="finding-title">{result.local_name}</span>
                <span class="meta-chip">{result.entity_type}</span>
                <span class="status-tag status-tag-{result.status}">{auditStatusLabel(result.status)}</span>
                {#if result.platform}<span class="meta-chip">{result.platform}</span>{/if}
                {#if result.ref_type}<span class="meta-chip">{result.ref_type}</span>{/if}
              </div>
              <dl class="remote-comparison">
                <div class="comp-row">
                  <dt>Local</dt>
                  <dd>{result.local_name}</dd>
                </div>
                <div class="comp-row">
                  <dt>Remote</dt>
                  <dd>{result.remote_name ?? '—'}</dd>
                </div>
                {#if result.similarity_score != null}
                  <div class="comp-row">
                    <dt>Similarity</dt>
                    <dd class="mono">{Math.round(result.similarity_score * 100)}%</dd>
                  </div>
                {/if}
              </dl>
              <div class="remote-meta-row">
                {#if result.external_url}
                  <a class="audit-url" href={result.external_url} target="_blank" rel="noreferrer">
                    <span>Open reference</span>
                    <i class="pxi pxi-external-link" aria-hidden="true"></i>
                  </a>
                {/if}
                {#if result.checked_at}
                  <span class="checked-at mono">Checked {result.checked_at}</span>
                {/if}
              </div>
              <div class="audit-actions">
                {#if result.status === 'mismatch' && result.remote_name}
                  <button class="btn-primary btn-sm" onclick={() => applyRemoteName(result)}>Apply remote name</button>
                {/if}
                {#if result.status !== 'dismissed'}
                  <button class="btn-secondary btn-sm" onclick={() => dismissRemoteResult(result)}>Dismiss</button>
                {/if}
                {#if result.platform != null && result.ref_type != null}
                  <button class="btn-danger btn-sm" onclick={() => removeAuditedReference(result)}>
                    <i class="pxi pxi-trash" aria-hidden="true"></i>Delete reference
                  </button>
                {/if}
              </div>
            </article>
          {/each}
        </div>
      {/if}
    {/if}
  {:else}
    <div class="toolbar">
      <span class="count">{orphans.length} orphan{orphans.length !== 1 ? 's' : ''} · {playlistIssues.length} playlist issue{playlistIssues.length !== 1 ? 's' : ''}</span>
      <button class="btn-secondary btn-sm" onclick={loadCleanup} disabled={cleanupLoading}>
        {#if cleanupLoading}
          <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Refreshing…
        {:else}
          <i class="pxi pxi-refresh" aria-hidden="true"></i>Refresh
        {/if}
      </button>
    </div>

    {#if cleanupError}
      <div class="callout callout-error" role="alert">
        <i class="pxi pxi-square-alert" aria-hidden="true"></i>
        <div class="callout-body">
          <strong>Cleanup error</strong>
          <span>{cleanupError}</span>
        </div>
      </div>
    {/if}
    {#if cleanupMessage}
      <div class="callout callout-success" role="status">
        <i class="pxi pxi-check" aria-hidden="true"></i>
        <div class="callout-body"><span>{cleanupMessage}</span></div>
      </div>
    {/if}

    {#if cleanupLoading}
      <ul class="skeleton-list" aria-hidden="true">
        {#each { length: 3 } as _}
          <li class="skeleton-card">
            <div class="sk sk-head"></div>
            <div class="sk sk-sub"></div>
          </li>
        {/each}
      </ul>
    {:else}
      <div class="cleanup-grid">
        <section class="cleanup-card">
          <div class="cleanup-head">
            <h2>Orphans</h2>
            <span class="meta-chip mono">{orphans.length}</span>
          </div>
          <p class="cleanup-desc">Artists and albums with no linked tracks.</p>
          {#if orphans.length > 0}
            <div class="chip-list">
              {#each orphans as orphan (orphan.entity_type + orphan.id)}
                <span class="entity-chip mono">{orphan.entity_type} #{orphan.id} — {orphan.name}</span>
              {/each}
            </div>
          {:else}
            <p class="cleanup-ok"><i class="pxi pxi-check" aria-hidden="true"></i>No orphaned records found.</p>
          {/if}
          <div class="cleanup-actions">
            <button class="btn-danger btn-sm" onclick={removeOrphans} disabled={cleanupWorking || orphans.length === 0}>
              <i class="pxi pxi-trash" aria-hidden="true"></i>Delete all orphans
            </button>
          </div>
        </section>

        <section class="cleanup-card">
          <div class="cleanup-head">
            <h2>Playlist consistency</h2>
            <span class="meta-chip mono">{playlistIssues.length}</span>
          </div>
          <p class="cleanup-desc">Missing or duplicate positions are repaired into a deterministic zero-based order.</p>
          {#if playlistIssues.length === 0}
            <p class="cleanup-ok"><i class="pxi pxi-check" aria-hidden="true"></i>No playlist position issues found.</p>
          {:else}
            <ul class="detail-list">
              {#each playlistIssues as issue (issue.playlist_id)}
                <li class="detail-row">
                  <div class="detail-main">
                    <span class="detail-title">{issue.playlist_name}</span>
                    <span class="detail-sub mono">
                      {issue.track_count} tracks · {issue.missing_positions} missing · duplicates: {issue.duplicate_positions.join(', ') || 'none'}
                    </span>
                  </div>
                  <button class="btn-primary btn-sm" onclick={() => fixPlaylist(issue)} disabled={cleanupWorking}>
                    Renumber
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="cleanup-card">
          <div class="cleanup-head">
            <h2>AI cleanup log</h2>
            <span class="meta-chip mono">{cleanupLog.length}</span>
          </div>
          <p class="cleanup-desc">Metadata changes captured during SoundCloud AI cleanup.</p>
          {#if cleanupLog.length === 0}
            <p class="cleanup-muted">No cleanup changes recorded yet.</p>
          {:else}
            <ul class="detail-list">
              {#each cleanupLog as entry (entry.id)}
                <li class="detail-row log-entry">
                  <div class="log-titles">
                    <strong>{entry.before_title}</strong>
                    <i class="pxi pxi-arrow-right" aria-hidden="true"></i>
                    <strong>{entry.after_title}</strong>
                  </div>
                  <div class="log-meta mono">
                    <span>{entry.before_artists.join(', ') || '—'} → {entry.after_artists.join(', ') || '—'}</span>
                    <span>{entry.created_at ?? 'pending timestamp'}</span>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="cleanup-card">
          <div class="cleanup-head">
            <h2>Covers &amp; icons</h2>
          </div>
          <p class="cleanup-desc">Fetch missing images from existing references using best-effort provider lookups.</p>
          <div class="cleanup-actions">
            <button class="btn-secondary btn-sm" onclick={() => fetchImages('icons')} disabled={iconsFetching}>
              {#if iconsFetching}
                <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Fetching icons…
              {:else}
                <i class="pxi pxi-user" aria-hidden="true"></i>Fetch artist icons
              {/if}
            </button>
            <button class="btn-secondary btn-sm" onclick={() => fetchImages('covers')} disabled={coversFetching}>
              {#if coversFetching}
                <i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Fetching covers…
              {:else}
                <i class="pxi pxi-image" aria-hidden="true"></i>Fetch album covers
              {/if}
            </button>
          </div>
        </section>
      </div>
    {/if}
  {/if}
</div>

<style>
  .dq-page {
    width: 100%;
    box-sizing: border-box;
    padding: var(--space-page);
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  /* ── Header ──────────────────────────────────────────────────────────── */
  .page-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }
  .header-text {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    max-width: 68ch;
  }
  h1 {
    margin: 0;
    font-size: 28px;
    font-weight: 600;
    line-height: 1.05;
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
  .lede,
  .tab-hint {
    margin: 0;
    max-width: 72ch;
    font-size: 14px;
    line-height: 1.45;
    color: var(--muted);
  }
  .lede { margin-top: 4px; }

  /* ── Tabs & Toolbar ──────────────────────────────────────────────────── */
  .tabs { margin-bottom: 0; }
  .tab-count {
    font-variant-numeric: tabular-nums;
    letter-spacing: 0;
    color: var(--muted-2);
  }
  .tab-count--warning { color: var(--warning); }

  .toolbar {
    margin-bottom: 0;
  }
  .toolbar-buttons {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .chip-count {
    font-variant-numeric: tabular-nums;
    color: var(--muted-2);
  }

  /* ── Duplicate Groups ────────────────────────────────────────────────── */
  .group-list {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .group-card {
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
    background: transparent;
    overflow: hidden;
    transition: border-color var(--motion-fast) var(--ease-out);
  }
  .group-card:hover {
    border-color: var(--border-strong);
  }
  .group-header {
    padding: 14px 16px;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    border-bottom: 1px solid var(--border-soft);
  }
  .group-title-wrap {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .group-title {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-bright);
  }
  .group-subtitle {
    font-size: 13px;
    color: var(--muted);
  }
  .suggested-tag {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    min-height: 24px;
    padding: 0 8px;
    border: 1px solid color-mix(in srgb, var(--success) 35%, transparent);
    border-radius: var(--radius-chip);
    background: color-mix(in srgb, var(--success) 10%, transparent);
    color: var(--success);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.04em;
    white-space: nowrap;
  }

  .candidate-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 260px), 1fr));
    gap: 12px;
    padding: 16px;
  }
  .candidate {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface);
    transition: border-color var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out);
  }
  .candidate.target {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 7%, var(--surface));
  }
  .candidate-heading {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .candidate-ident {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .candidate-name {
    font-size: 14px;
    font-weight: 600;
    line-height: 1.35;
    color: var(--text-bright);
    overflow-wrap: anywhere;
  }
  .candidate-id {
    font-size: 12px;
    color: var(--muted-2);
  }
  .target-choice {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-chip);
    background: transparent;
    color: var(--muted);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    cursor: pointer;
    user-select: none;
  }
  .target-choice.selected {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: var(--accent-muted);
    color: var(--text-bright);
  }
  .target-choice input {
    width: auto;
    margin: 0;
  }
  .candidate-meta {
    font-size: 13px;
    line-height: 1.4;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .candidate-meta.mono {
    font-size: 12px;
    color: var(--muted-2);
  }
  .reference-links {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }
  .ref-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 7px;
    border: 1px solid var(--border);
    border-radius: var(--radius-chip);
    background: var(--bg);
    color: var(--text);
    font-family: var(--font-mono);
    font-size: 11px;
    text-decoration: none;
  }
  .ref-chip .pxi { font-size: 12px; color: var(--muted-2); }
  a.ref-chip:hover {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    color: var(--accent);
  }
  a.ref-chip:hover .pxi { color: var(--accent); }
  .ref-chip.muted { color: var(--muted-2); }
  .candidate-footer {
    margin-top: auto;
    padding-top: 6px;
  }

  .group-actions {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding: 12px 16px;
    border-top: 1px solid var(--border-soft);
  }

  /* ── Ignored Pairs ───────────────────────────────────────────────────── */
  .ignored-list {
    border-top: 1px solid var(--border);
    padding-top: 14px;
  }
  .ignored-summary {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    list-style: none;
  }
  .ignored-summary::-webkit-details-marker { display: none; }
  .ignored-summary .pxi {
    font-size: 16px;
    transition: transform var(--motion-fast) var(--ease-out);
  }
  .ignored-list[open] .ignored-summary .pxi {
    transform: rotate(90deg);
  }
  .ignored-summary:hover { color: var(--text-bright); }
  .ignored-count { color: var(--muted-2); }
  .ignored-empty {
    margin: 12px 0 0;
    font-size: 13px;
    color: var(--muted-2);
  }
  .ignored-list .detail-list {
    margin-top: 12px;
  }

  /* ── Shared Hairline Detail Lists ────────────────────────────────────── */
  .detail-list {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
  }
  .detail-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 44px;
    padding: 10px 12px;
    font-size: 13px;
  }
  .detail-row + .detail-row {
    border-top: 1px solid var(--border-soft);
  }
  .detail-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .detail-title {
    font-weight: 600;
    color: var(--text-bright);
  }
  .detail-sub {
    font-size: 12px;
    color: var(--muted);
  }

  /* ── Findings & Remote Audit ─────────────────────────────────────────── */
  .findings {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .finding-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
    background: transparent;
    transition: border-color var(--motion-fast) var(--ease-out);
  }
  .finding-card:hover {
    border-color: var(--border-strong);
  }
  .remote-result.status-dismissed {
    opacity: 0.7;
  }
  .finding-header {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .finding-title {
    font-size: 15px;
    font-weight: 600;
    color: var(--text-bright);
  }
  .status-tag {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 24px;
    padding: 0 8px;
    border: 1px solid color-mix(in srgb, currentColor 35%, transparent);
    border-radius: var(--radius-chip);
    background: color-mix(in srgb, currentColor 10%, transparent);
    color: var(--muted);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .kind-tag-conflicting_reference,
  .status-tag-mismatch { color: var(--error); }
  .kind-tag-multiple_platform_references,
  .kind-tag-platform_url_mismatch,
  .status-tag-unreachable,
  .status-tag-unsupported { color: var(--warning); }
  .status-tag-missing { color: var(--accent); }
  .status-tag-ok { color: var(--success); }
  .kind-tag-track_missing_source_reference,
  .status-tag-dismissed { color: var(--muted); }

  .meta-chip {
    display: inline-flex;
    align-items: center;
    min-height: 22px;
    padding: 0 7px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--surface);
    color: var(--muted);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .finding-message {
    margin: 0;
    font-size: 14px;
    line-height: 1.45;
    color: var(--text);
  }
  .finding-entities,
  .chip-list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .entity-chip {
    display: inline-flex;
    align-items: center;
    min-height: 24px;
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-chip);
    background: var(--surface);
    color: var(--muted);
    font-size: 12px;
  }

  .remote-filters {
    display: grid;
    grid-template-columns: minmax(220px, 1fr) 170px 150px;
    gap: 8px;
  }
  .search-field {
    position: relative;
    min-width: 0;
  }
  .field-icon {
    position: absolute;
    top: 50%;
    left: 12px;
    margin-top: -8px;
    font-size: 16px;
    line-height: 1;
    color: var(--muted-2);
    pointer-events: none;
    transition: color var(--motion-fast) var(--ease-out);
  }
  .search-field:focus-within .field-icon { color: var(--accent); }
  .remote-search {
    min-height: 36px;
    padding: 0 12px 0 36px;
    font-size: 14px;
  }
  .filter-select {
    min-width: 0;
    min-height: 36px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--text);
    font-family: inherit;
    font-size: 13px;
  }

  .remote-comparison {
    margin: 0;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 8px 16px;
    padding: 10px 12px;
    border: 1px solid var(--border-soft);
    border-radius: var(--radius-control);
    background: var(--surface);
  }
  .comp-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .comp-row dt {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted-2);
  }
  .comp-row dd {
    margin: 0;
    font-size: 13px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .remote-meta-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 16px;
  }
  .audit-url {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 13px;
    color: var(--accent);
    text-decoration: none;
  }
  .audit-url:hover { text-decoration: underline; }
  .audit-url .pxi { font-size: 14px; }
  .checked-at {
    font-size: 12px;
    color: var(--muted-2);
  }
  .audit-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  /* ── Cleanup ─────────────────────────────────────────────────────────── */
  .cleanup-grid {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .cleanup-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
    background: transparent;
  }
  .cleanup-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .cleanup-head h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-bright);
  }
  .cleanup-desc {
    margin: 0;
    font-size: 14px;
    line-height: 1.45;
    color: var(--muted);
  }
  .cleanup-ok {
    margin: 0;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--success);
  }
  .cleanup-ok .pxi { font-size: 16px; }
  .cleanup-muted {
    margin: 0;
    font-size: 13px;
    color: var(--muted-2);
  }
  .cleanup-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .log-entry {
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  .log-titles {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 13px;
    color: var(--text-bright);
  }
  .log-titles .pxi {
    font-size: 14px;
    color: var(--muted-2);
  }
  .log-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    font-size: 12px;
    color: var(--muted-2);
  }

  /* ── Loading skeleton ────────────────────────────────────────────────── */
  .skeleton-list {
    list-style: none;
    padding: 0;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .skeleton-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
  }
  .sk-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 12px;
  }
  .sk {
    display: block;
    border-radius: 2px;
    background: var(--surface-2);
    animation: sk-pulse 1.3s steps(4) infinite;
  }
  .sk-head { width: 32%; height: 14px; }
  .sk-sub { width: 58%; height: 10px; }
  .sk-box { height: 76px; border-radius: var(--radius-control); }
  @keyframes sk-pulse {
    50% { opacity: 0.45; }
  }
  @media (prefers-reduced-motion: reduce) {
    .sk { animation: none; }
  }

  @media (max-width: 640px) {
    .group-header {
      flex-direction: column;
      align-items: flex-start;
    }
    .remote-filters {
      grid-template-columns: 1fr;
    }
  }
  @media (max-width: 860px), (hover: none) and (pointer: coarse) {
    .remote-search,
    .filter-select {
      min-height: 44px;
    }
  }
</style>
