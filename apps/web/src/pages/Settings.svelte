<script lang="ts">
  import { onMount } from 'svelte';
  import { runNavigation } from '../lib/navigation-motion';
  import {
    getAppSettings,
    updateAppSettings,
    resetAppSetting,
    getSoundcloudStatus,
    connectSoundcloud,
    disconnectSoundcloud,
    getSpotifyAudioStatus,
    setSpotifyAudioEnabled,
    connectSpotifyAudio,
    completeSpotifyAudio,
    disconnectSpotifyAudio,
    downloadUrl,
    getLastfmStatus,
    setLastfmCredentials,
    lastfmLogin,
    lastfmComplete,
    disconnectLastfm,
  } from '../lib/api';
  import type {
    AppSettingsResponseDto,
    ConfigSource,
    SoundcloudStatusDto,
    SpotifyAudioStatusDto,
    LastfmStatusDto,
  } from '../lib/api';
  import { isScrobbleEnabled, setScrobbleEnabled, refreshStatus as refreshScrobbler } from '../lib/scrobbler';

  // ── Tab ────────────────────────────────────────────────────────────────────
  type Tab = 'connections' | 'general' | 'all';

  let {
    initialTab = 'connections',
  }: {
    initialTab?: Tab;
  } = $props();

  let activeTab: Tab = $state(initialTab);

  function switchTab(tab: Tab) {
    if (tab === activeTab) return;
    void runNavigation(() => { activeTab = tab; });
  }

  // ── Config field definitions ───────────────────────────────────────────────
  type FieldType = 'string' | 'number' | 'float' | 'boolean' | 'list' | 'select' | 'secret';

  interface FieldDef {
    key: string;
    label: string;
    type: FieldType;
    description?: string;
    placeholder?: string;
    options?: { value: string | number; label: string }[];
    nullable?: boolean;
  }

  interface SectionDef {
    title: string;
    description?: string;
    fields: FieldDef[];
  }

  // Curated, high-signal settings most likely to be changed day-to-day.
  const GENERAL_SECTIONS: SectionDef[] = [
    {
      title: 'Audio & Quality',
      description: 'Format, provider priority, and quality rules applied to every download.',
      fields: [
        { key: 'downloader.audio_format', label: 'Audio format', type: 'string', description: '"best" keeps the best taggable native stream without re-encoding.' },
        { key: 'downloader.provider_order', label: 'Provider order', type: 'list', description: 'Priority chain: slskd, deemix, spotify, youtube_music, youtube.' },
        { key: 'downloader.prefer_original', label: 'Prefer SoundCloud originals', type: 'boolean', description: 'Download uploader-provided originals (often FLAC) when available.' },
        { key: 'downloader.upgrade_existing', label: 'Upgrade existing tracks', type: 'boolean', description: 'Replace an existing library file when a higher quality source is found.' },
        { key: 'downloader.quality.require_lossless', label: 'Require lossless', type: 'boolean', description: 'Send lossy downloads to manual validation.' },
        { key: 'downloader.quality.minimum_bitrate_kbps', label: 'Minimum bitrate (kbps)', type: 'number', nullable: true, placeholder: 'None', description: 'Lossy downloads below this bitrate are routed to manual validation.' },
        { key: 'downloader.quality.auto_upgrade.enabled', label: 'Background auto-upgrade', type: 'boolean', description: 'Periodically try to upgrade lossy library tracks to lossless.' },
      ],
    },
    {
      title: 'Metadata & Lyrics',
      description: 'Enrichment sources, sidecar lyrics, and AI cleanup.',
      fields: [
        { key: 'tagger.metadata_providers', label: 'Metadata providers', type: 'list', description: 'Priority order: musicbrainz, bandcamp, spotify, soundex.' },
        { key: 'tagger.fetch_lyrics', label: 'Fetch .lrc lyrics (LRCLIB)', type: 'boolean', description: 'Write synchronized .lrc sidecar files next to finalized tracks.' },
        { key: 'ai.enabled', label: 'AI metadata cleanup', type: 'boolean', description: 'Clean noisy titles/artists (e.g. SoundCloud) with an LLM.' },
        { key: 'ai.provider_order', label: 'AI provider order', type: 'list', description: 'openrouter, ollama.' },
      ],
    },
    {
      title: 'Proxy',
      description: 'Optional HTTP/SOCKS proxy rotation for fetchers and downloads.',
      fields: [
        { key: 'proxy.enabled', label: 'Enable proxy rotation', type: 'boolean' },
        {
          key: 'proxy.strategy',
          label: 'Rotation strategy',
          type: 'select',
          nullable: true,
          options: [
            { value: 'round_robin', label: 'Round robin' },
            { value: 'random', label: 'Random' },
            { value: 'sticky_per_hour', label: 'Sticky per hour' },
            { value: 'first_available', label: 'First available' },
          ],
        },
        { key: 'proxy.urls', label: 'Proxy URLs', type: 'list', description: 'Comma-separated proxy URLs.' },
      ],
    },
  ];

  const CONNECTION_SERVICE_SECTIONS: SectionDef[] = [
    {
      title: 'Soulseek (slskd)',
      description: 'Self-hosted Soulseek daemon for lossless P2P audio downloads.',
      fields: [
        { key: 'downloader.slskd.enabled', label: 'Enable slskd', type: 'boolean' },
        { key: 'downloader.slskd.url', label: 'slskd URL', type: 'string', nullable: true, placeholder: 'http://localhost:5030' },
        { key: 'downloader.slskd.api_key', label: 'slskd API key', type: 'secret', nullable: true },
        { key: 'downloader.slskd.prefer_lossless', label: 'Prefer lossless', type: 'boolean' },
      ],
    },
    {
      title: 'Deemix (Deezer)',
      description: 'Self-hosted Deemix server for Deezer FLAC / MP3 downloads.',
      fields: [
        { key: 'downloader.deemix.enabled', label: 'Enable deemix', type: 'boolean' },
        { key: 'downloader.deemix.url', label: 'deemix URL', type: 'string', nullable: true, placeholder: 'http://localhost:6595' },
        { key: 'downloader.deemix.arl', label: 'Deezer ARL token', type: 'secret', nullable: true },
        {
          key: 'downloader.deemix.bitrate',
          label: 'Target bitrate',
          type: 'select',
          options: [
            { value: 9, label: 'FLAC (9)' },
            { value: 3, label: 'MP3 320 (3)' },
            { value: 1, label: 'MP3 128 (1)' },
          ],
        },
      ],
    },
  ];

  // Hints for known fields (select options, nullable, float, secret) used by "All settings"
  // when rendering the raw Rust Config struct tree.
  const FIELD_HINTS: Record<string, Partial<FieldDef>> = {
    'logs.level': {
      type: 'select',
      options: [
        { value: 'error', label: 'error' },
        { value: 'warn', label: 'warn' },
        { value: 'info', label: 'info' },
        { value: 'debug', label: 'debug' },
        { value: 'trace', label: 'trace' },
      ],
    },
    'database.pool_size': { type: 'number', nullable: true },
    'server.host': { type: 'string', nullable: true },
    'server.port': { type: 'number', nullable: true },
    'playlists.m3u8_dir': { type: 'string', nullable: true },
    'providers.spotify.client_id': { type: 'string', nullable: true },
    'providers.spotify.client_secret': { type: 'secret', nullable: true },
    'ai.openrouter.api_key': { type: 'secret', nullable: true },
    'ai.openrouter.model': { type: 'string', nullable: true },
    'ai.openrouter.provider': { type: 'string', nullable: true },
    'ai.openrouter.base_url': { type: 'string', nullable: true },
    'ai.openrouter.timeout': { type: 'number', nullable: true },
    'ai.ollama.host': { type: 'string', nullable: true },
    'ai.ollama.port': { type: 'number', nullable: true },
    'ai.ollama.model': { type: 'string', nullable: true },
    'ai.ollama.timeout': { type: 'number', nullable: true },
    'proxy.enabled': { type: 'boolean' },
    'proxy.urls': { type: 'list' },
    'proxy.strategy': {
      type: 'select',
      nullable: true,
      options: [
        { value: 'round_robin', label: 'round_robin' },
        { value: 'random', label: 'random' },
        { value: 'sticky_per_hour', label: 'sticky_per_hour' },
        { value: 'first_available', label: 'first_available' },
      ],
    },
    'proxy.no_proxy': { type: 'list', nullable: true },
    'tagger.acoustid_api_key': { type: 'secret', nullable: true },
    'tagger.soundex_url': { type: 'string', nullable: true },
    'tagger.soundex_token': { type: 'secret', nullable: true },
    'downloader.upgrade_bitrate_margin': { type: 'float' },
    'downloader.prefer_spotify_audio': {
      type: 'select',
      nullable: true,
      options: [
        { value: 'true', label: 'true' },
        { value: 'false', label: 'false' },
      ],
    },
    'downloader.cookies_file': { type: 'string', nullable: true },
    'downloader.youtube_cookies_file': { type: 'string', nullable: true },
    'downloader.soundcloud_cookies_file': { type: 'string', nullable: true },
    'downloader.ytdlp.binary_url': { type: 'string', nullable: true },
    'downloader.ytdlp.sha256': { type: 'string', nullable: true },
    'downloader.slskd.url': { type: 'string', nullable: true },
    'downloader.slskd.api_key': { type: 'secret', nullable: true },
    'downloader.slskd.download_dir': { type: 'string', nullable: true },
    'downloader.slskd.remote_path_prefix': { type: 'string', nullable: true },
    'downloader.slskd.local_path_prefix': { type: 'string', nullable: true },
    'downloader.slskd.max_queue_length': { type: 'number', nullable: true },
    'downloader.slskd.min_bitrate_kbps': { type: 'number', nullable: true },
    'downloader.deemix.url': { type: 'string', nullable: true },
    'downloader.deemix.arl': { type: 'secret', nullable: true },
    'downloader.deemix.bitrate': {
      type: 'select',
      options: [
        { value: 9, label: '9 (FLAC)' },
        { value: 3, label: '3 (MP3 320)' },
        { value: 1, label: '1 (MP3 128)' },
      ],
    },
    'downloader.deemix.download_dir': { type: 'string', nullable: true },
    'downloader.deemix.remote_path_prefix': { type: 'string', nullable: true },
    'downloader.deemix.local_path_prefix': { type: 'string', nullable: true },
    'downloader.quality.minimum_bitrate_kbps': { type: 'number', nullable: true },
  };

  // Skeletons for Option<Struct> fields so their sub-fields still appear in "All settings" when null.
  const OPTIONAL_STRUCT_SKELETONS: Record<string, Record<string, unknown>> = {
    'providers.spotify': { client_id: null, client_secret: null },
    'ai.openrouter': { api_key: null, model: null, provider: null, base_url: null, timeout: null },
    'ai.ollama': { host: null, port: null, model: null, timeout: null },
    'proxy': { enabled: false, urls: [], strategy: null, no_proxy: null },
  };

  // Top-level Rust struct order matching `packages/config/src/models.rs::Config`.
  const RUST_STRUCT_ORDER = [
    'general',
    'logs',
    'database',
    'providers',
    'ai',
    'proxy',
    'tagger',
    'server',
    'playlists',
    'downloader',
  ];

  interface RawEntry {
    key: string;
    field: FieldDef;
  }

  interface RawGroup {
    structName: string;
    entries: RawEntry[];
  }

  let appSettings: AppSettingsResponseDto | null = $state(null);
  let cfgLoading = $state(true);
  let cfgSaving = $state(false);
  let cfgError: string | null = $state(null);
  let cfgSuccess: string | null = $state(null);
  let drafts: Record<string, unknown> = $state({});
  let allFilter = $state('');

  function getNested(obj: unknown, dottedKey: string): unknown {
    let cur = obj;
    for (const part of dottedKey.split('.')) {
      if (cur == null || typeof cur !== 'object') return undefined;
      cur = (cur as Record<string, unknown>)[part];
    }
    return cur;
  }

  function inferFieldDef(key: string, val: unknown, secretKeys: string[]): FieldDef {
    const hint = FIELD_HINTS[key] ?? {};
    let type: FieldType = hint.type ?? 'string';
    if (!hint.type) {
      if (secretKeys.includes(key)) type = 'secret';
      else if (typeof val === 'boolean') type = 'boolean';
      else if (Array.isArray(val)) type = 'list';
      else if (typeof val === 'number') type = Number.isInteger(val) ? 'number' : 'float';
      else type = 'string';
    }
    return {
      key,
      label: key.split('.').slice(1).join('.'),
      type,
      nullable: hint.nullable ?? (val === null),
      options: hint.options,
    };
  }

  function flattenStruct(
    obj: Record<string, unknown>,
    prefix: string,
    secretKeys: string[],
    out: RawEntry[],
  ) {
    for (const [k, rawVal] of Object.entries(obj)) {
      const fullKey = prefix ? `${prefix}.${k}` : k;
      const val = rawVal === null && OPTIONAL_STRUCT_SKELETONS[fullKey]
        ? OPTIONAL_STRUCT_SKELETONS[fullKey]
        : rawVal;

      if (val !== null && typeof val === 'object' && !Array.isArray(val)) {
        flattenStruct(val as Record<string, unknown>, fullKey, secretKeys, out);
      } else {
        out.push({ key: fullKey, field: inferFieldDef(fullKey, val, secretKeys) });
      }
    }
  }

  const allStructGroups: RawGroup[] = $derived.by(() => {
    if (!appSettings) return [];
    const cfg = appSettings.config;
    const keys = [
      ...RUST_STRUCT_ORDER.filter((k) => k in cfg),
      ...Object.keys(cfg).filter((k) => !RUST_STRUCT_ORDER.includes(k)),
    ];
    return keys.map((topKey) => {
      const rawVal = cfg[topKey];
      const obj = (rawVal === null && OPTIONAL_STRUCT_SKELETONS[topKey]
        ? OPTIONAL_STRUCT_SKELETONS[topKey]
        : rawVal) as Record<string, unknown>;
      const entries: RawEntry[] = [];
      if (obj && typeof obj === 'object' && !Array.isArray(obj)) {
        flattenStruct(obj, topKey, appSettings!.secret_keys, entries);
      }
      return { structName: topKey, entries };
    });
  });

  const filteredStructGroups: RawGroup[] = $derived.by(() => {
    const q = allFilter.trim().toLowerCase();
    if (!q) return allStructGroups;
    return allStructGroups
      .map((g) => ({
        structName: g.structName,
        entries: g.entries.filter((e) => e.key.toLowerCase().includes(q)),
      }))
      .filter((g) => g.entries.length > 0);
  });

  const allFieldDefs: Record<string, FieldDef> = $derived.by(() => {
    const map: Record<string, FieldDef> = {};
    for (const g of allStructGroups) {
      for (const e of g.entries) {
        map[e.key] = e.field;
      }
    }
    for (const sec of [...GENERAL_SECTIONS, ...CONNECTION_SERVICE_SECTIONS]) {
      for (const f of sec.fields) {
        map[f.key] = f;
      }
    }
    return map;
  });

  function formatDraftValue(val: unknown, def: FieldDef): unknown {
    if (def.type === 'boolean') return Boolean(val);
    if (def.type === 'list') return Array.isArray(val) ? val.join(', ') : '';
    if (def.type === 'select') return val == null ? '' : String(val);
    if (val == null) return '';
    return String(val);
  }

  function syncDrafts(res: AppSettingsResponseDto) {
    const next: Record<string, unknown> = {};
    // Populate from full Rust struct tree first, then curated overrides
    const tempGroups: RawEntry[] = [];
    for (const topKey of Object.keys(res.config)) {
      const rawVal = res.config[topKey];
      const obj = (rawVal === null && OPTIONAL_STRUCT_SKELETONS[topKey]
        ? OPTIONAL_STRUCT_SKELETONS[topKey]
        : rawVal) as Record<string, unknown>;
      if (obj && typeof obj === 'object' && !Array.isArray(obj)) {
        flattenStruct(obj, topKey, res.secret_keys, tempGroups);
      }
    }
    for (const e of tempGroups) {
      next[e.key] = formatDraftValue(getNested(res.config, e.key), e.field);
    }
    for (const sec of [...GENERAL_SECTIONS, ...CONNECTION_SERVICE_SECTIONS]) {
      for (const f of sec.fields) {
        next[f.key] = formatDraftValue(getNested(res.config, f.key), f);
      }
    }
    drafts = next;
  }

  async function loadAppSettings() {
    cfgLoading = true;
    cfgError = null;
    try {
      const res = await getAppSettings();
      appSettings = res;
      syncDrafts(res);
    } catch (e: unknown) {
      cfgError = e instanceof Error ? e.message : String(e);
    } finally {
      cfgLoading = false;
    }
  }

  function parseFieldValue(raw: unknown, def: FieldDef): unknown {
    if (def.type === 'boolean') return Boolean(raw);
    if (def.type === 'list') {
      const str = String(raw ?? '').trim();
      if (!str) return def.nullable ? null : [];
      return str.split(',').map((s) => s.trim()).filter(Boolean);
    }
    if (def.type === 'number' || def.type === 'float') {
      const str = String(raw ?? '').trim();
      if (!str) return def.nullable ? null : 0;
      const n = def.type === 'number' ? parseInt(str, 10) : parseFloat(str);
      if (Number.isNaN(n)) throw new Error(`Invalid number for ${def.key}`);
      return n;
    }
    if (def.type === 'select') {
      const str = String(raw ?? '').trim();
      if (!str) return def.nullable ? null : '';
      if (str === 'true') return true;
      if (str === 'false') return false;
      const opt = def.options?.find((o) => String(o.value) === str);
      return opt ? opt.value : str;
    }
    const str = String(raw ?? '');
    if (str.trim() === '' && def.nullable) return null;
    return str;
  }

  const dirtyKeys = $derived.by(() => {
    if (!appSettings) return [] as string[];
    const keys: string[] = [];
    for (const [key, def] of Object.entries(allFieldDefs)) {
      const orig = formatDraftValue(getNested(appSettings.config, key), def);
      if (drafts[key] !== orig) {
        keys.push(key);
      }
    }
    return keys;
  });

  async function handleSaveConfig(e: SubmitEvent) {
    e.preventDefault();
    if (!appSettings || cfgSaving || dirtyKeys.length === 0) return;
    cfgSaving = true;
    cfgError = null;
    cfgSuccess = null;
    try {
      const updates: Record<string, unknown> = {};
      for (const key of dirtyKeys) {
        const def = allFieldDefs[key];
        if (def) {
          updates[key] = parseFieldValue(drafts[key], def);
        }
      }
      const res = await updateAppSettings(updates);
      appSettings = res;
      syncDrafts(res);
      cfgSuccess = `Saved ${Object.keys(updates).length} setting(s) and reloaded live configuration.`;
      setTimeout(() => (cfgSuccess = null), 5000);
    } catch (err: unknown) {
      cfgError = err instanceof Error ? err.message : String(err);
    } finally {
      cfgSaving = false;
    }
  }

  function handleDiscardConfig() {
    if (appSettings) {
      syncDrafts(appSettings);
      cfgError = null;
    }
  }

  async function handleResetKey(key: string) {
    if (cfgSaving) return;
    cfgSaving = true;
    cfgError = null;
    cfgSuccess = null;
    try {
      const res = await resetAppSetting(key);
      appSettings = res;
      syncDrafts(res);
      cfgSuccess = `Reset '${key}' to config.toml / default.`;
      setTimeout(() => (cfgSuccess = null), 4000);
    } catch (err: unknown) {
      cfgError = err instanceof Error ? err.message : String(err);
    } finally {
      cfgSaving = false;
    }
  }

  function sourceOf(key: string): ConfigSource {
    return appSettings?.sources[key] ?? 'default';
  }

  function isReadonly(key: string): boolean {
    if (!appSettings) return false;
    if (appSettings.readonly_keys.includes(key)) return true;
    return sourceOf(key) === 'env';
  }

  function needsRestart(key: string): boolean {
    return appSettings?.restart_required_keys.includes(key) ?? false;
  }

  // ── SoundCloud ───────────────────────────────────────────────────────────────
  let scStatus: SoundcloudStatusDto | null = $state(null);
  let scLoading = $state(true);
  let scToken = $state('');
  let scPending = $state(false);
  let scError: string | null = $state(null);
  let scSuccess: string | null = $state(null);

  async function loadSoundcloud() {
    scLoading = true;
    scError = null;
    try {
      scStatus = await getSoundcloudStatus();
    } catch (e: unknown) {
      scError = e instanceof Error ? e.message : String(e);
    } finally {
      scLoading = false;
    }
  }

  async function handleConnect(e: SubmitEvent) {
    e.preventDefault();
    const token = scToken.trim();
    if (!token || scPending) return;
    scPending = true;
    scError = null;
    scSuccess = null;
    try {
      scStatus = await connectSoundcloud(token);
      scToken = '';
      scSuccess = 'SoundCloud account connected.';
    } catch (e: unknown) {
      scError = e instanceof Error ? e.message : String(e);
    } finally {
      scPending = false;
    }
  }

  async function handleDisconnect() {
    scPending = true;
    scError = null;
    scSuccess = null;
    try {
      scStatus = await disconnectSoundcloud();
      scToken = '';
    } catch (e: unknown) {
      scError = e instanceof Error ? e.message : String(e);
    } finally {
      scPending = false;
    }
  }

  const SOUNDCLOUD_LIKES_URL = 'https://soundcloud.com/you/likes';

  async function handleSyncLikes() {
    scPending = true;
    scError = null;
    scSuccess = null;
    try {
      await downloadUrl(SOUNDCLOUD_LIKES_URL);
      scSuccess = 'Likes sync started. Follow its progress on the Tasks page.';
    } catch (e: unknown) {
      scError = e instanceof Error ? e.message : String(e);
    } finally {
      scPending = false;
    }
  }

  // ── Spotify audio (librespot) ─────────────────────────────────────────────────
  let spaStatus: SpotifyAudioStatusDto | null = $state(null);
  let spaLoading = $state(true);
  let spaPending = $state(false);
  let spaError: string | null = $state(null);
  let spaSuccess: string | null = $state(null);
  let spaAuthorizing = $state(false);
  let spaRedirectUrl = $state('');

  async function loadSpotifyAudio() {
    spaLoading = true;
    spaError = null;
    try {
      spaStatus = await getSpotifyAudioStatus();
    } catch (e: unknown) {
      spaError = e instanceof Error ? e.message : String(e);
    } finally {
      spaLoading = false;
    }
  }

  const SPOTIFY_LIKED_URL = 'https://open.spotify.com/collection/tracks';

  async function handleSpotifyAudioConnect() {
    if (spaPending) return;
    spaPending = true;
    spaError = null;
    spaSuccess = null;
    try {
      const authorizeUrl = await connectSpotifyAudio();
      window.open(authorizeUrl, '_blank', 'noopener');
      spaAuthorizing = true;
      spaSuccess = 'Approve in the Spotify tab, then paste the URL it lands on below.';
    } catch (e: unknown) {
      spaError = e instanceof Error ? e.message : String(e);
    } finally {
      spaPending = false;
    }
  }

  async function handleSpotifyAudioComplete() {
    if (spaPending || !spaRedirectUrl.trim()) return;
    spaPending = true;
    spaError = null;
    spaSuccess = null;
    try {
      spaStatus = await completeSpotifyAudio(spaRedirectUrl.trim());
      spaAuthorizing = false;
      spaRedirectUrl = '';
      spaSuccess = `Spotify connected as ${spaStatus.username ?? 'your account'}.`;
    } catch (e: unknown) {
      spaError = e instanceof Error ? e.message : String(e);
    } finally {
      spaPending = false;
    }
  }

  async function handleToggleSpotifyDirectAudio(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const next = input.checked;
    if (spaPending) return;
    spaPending = true;
    spaError = null;
    spaSuccess = null;
    try {
      spaStatus = await setSpotifyAudioEnabled(next);
      spaSuccess = next
        ? 'Direct Spotify audio (librespot) enabled.'
        : 'Direct Spotify audio (librespot) disabled. Tracks will use your fallback provider chain.';
    } catch (err: unknown) {
      input.checked = !next;
      spaError = err instanceof Error ? err.message : String(err);
    } finally {
      spaPending = false;
    }
  }

  async function handleSpotifyAudioSyncLikes() {
    if (spaPending) return;
    spaPending = true;
    spaError = null;
    spaSuccess = null;
    try {
      await downloadUrl(SPOTIFY_LIKED_URL);
      spaSuccess = 'Liked Songs sync started. Follow its progress on the Tasks page.';
    } catch (e: unknown) {
      spaError = e instanceof Error ? e.message : String(e);
    } finally {
      spaPending = false;
    }
  }

  async function handleSpotifyAudioDisconnect() {
    spaPending = true;
    spaError = null;
    spaSuccess = null;
    try {
      spaStatus = await disconnectSpotifyAudio();
    } catch (e: unknown) {
      spaError = e instanceof Error ? e.message : String(e);
    } finally {
      spaPending = false;
    }
  }

  // ── Last.fm ───────────────────────────────────────────────────────────────────
  let lfmStatus: LastfmStatusDto | null = $state(null);
  let lfmLoading = $state(true);
  let lfmPending = $state(false);
  let lfmError: string | null = $state(null);
  let lfmSuccess: string | null = $state(null);
  let lfmKey = $state('');
  let lfmSecret = $state('');
  let lfmToken: string | null = $state(null);
  let lfmAuthUrl: string | null = $state(null);
  const LFM_PENDING = 'soundome:lastfm:pending';
  function savePending(url: string, token: string) {
    lfmAuthUrl = url;
    lfmToken = token;
    try {
      localStorage.setItem(LFM_PENDING, JSON.stringify({ url, token }));
    } catch {
      /* storage unavailable */
    }
  }
  function clearPending() {
    lfmAuthUrl = null;
    lfmToken = null;
    try {
      localStorage.removeItem(LFM_PENDING);
    } catch {
      /* storage unavailable */
    }
  }
  let scrobbleOn = $state(isScrobbleEnabled());

  async function loadLastfm() {
    lfmLoading = true;
    lfmError = null;
    try {
      lfmStatus = await getLastfmStatus();
      if (!lfmStatus.connected) {
        try {
          const raw = localStorage.getItem(LFM_PENDING);
          if (raw) {
            const p = JSON.parse(raw);
            lfmAuthUrl = typeof p?.url === 'string' ? p.url : null;
            lfmToken = typeof p?.token === 'string' ? p.token : null;
          }
        } catch {
          /* ignore malformed pending */
        }
      }
    } catch (e: unknown) {
      lfmError = e instanceof Error ? e.message : String(e);
    } finally {
      lfmLoading = false;
    }
  }

  async function handleLastfmCredentials(e: Event) {
    e.preventDefault();
    if (lfmPending || !lfmKey.trim() || !lfmSecret.trim()) return;
    lfmPending = true;
    lfmError = null;
    lfmSuccess = null;
    try {
      lfmStatus = await setLastfmCredentials(lfmKey.trim(), lfmSecret.trim());
      lfmSecret = '';
      lfmSuccess = 'API credentials saved. Now connect your account.';
    } catch (e: unknown) {
      lfmError = e instanceof Error ? e.message : String(e);
    } finally {
      lfmPending = false;
    }
  }

  async function handleLastfmConnect() {
    if (lfmPending) return;
    lfmPending = true;
    lfmError = null;
    lfmSuccess = null;
    try {
      const { url, token } = await lastfmLogin();
      savePending(url, token);
      window.open(url, '_blank', 'noopener');
    } catch (e: unknown) {
      lfmError = e instanceof Error ? e.message : String(e);
    } finally {
      lfmPending = false;
    }
  }

  async function handleLastfmComplete() {
    if (lfmPending || !lfmToken) return;
    lfmPending = true;
    lfmError = null;
    try {
      lfmStatus = await lastfmComplete(lfmToken);
      clearPending();
      refreshScrobbler();
      lfmSuccess = `Last.fm connected as ${lfmStatus.username ?? 'your account'}.`;
    } catch (e: unknown) {
      lfmError = e instanceof Error ? e.message : String(e);
    } finally {
      lfmPending = false;
    }
  }

  async function handleLastfmDisconnect() {
    lfmPending = true;
    lfmError = null;
    lfmSuccess = null;
    try {
      lfmStatus = await disconnectLastfm();
      refreshScrobbler();
      clearPending();
    } catch (e: unknown) {
      lfmError = e instanceof Error ? e.message : String(e);
    } finally {
      lfmPending = false;
    }
  }

  function toggleScrobble() {
    scrobbleOn = !scrobbleOn;
    setScrobbleEnabled(scrobbleOn);
  }

  const headerMeta = $derived.by(() => {
    const parts: string[] = [];
    if (appSettings) {
      const dbCount = Object.values(appSettings.sources).filter((s) => s === 'database').length;
      parts.push(`${dbCount} DB override${dbCount === 1 ? '' : 's'}`);
    }
    if (!scLoading && !spaLoading && !lfmLoading) {
      const connected = [scStatus, spaStatus, lfmStatus].filter((st) => st?.connected).length;
      parts.push(`${connected}/3 accounts connected`);
    }
    return parts.join(' · ');
  });

  onMount(() => {
    loadAppSettings();
    loadSoundcloud();
    loadSpotifyAudio();
    loadLastfm();
  });
</script>

{#snippet fieldRow(field: FieldDef, showKeyAsLabel: boolean)}
  {@const src = sourceOf(field.key)}
  {@const locked = isReadonly(field.key)}
  <div class="cfg-row">
    <div class="cfg-meta">
      <label class="cfg-label" class:mono={showKeyAsLabel} for={`cfg-${field.key}`}>
        {showKeyAsLabel ? field.key : field.label}
      </label>
      <div class="cfg-badges">
        <span class="tag" class:tag-db={src === 'database'} class:tag-env={src === 'env'} class:tag-file={src === 'file'}>
          {src}
        </span>
        {#if needsRestart(field.key)}
          <span class="tag tag-warn">restart</span>
        {/if}
      </div>
      {#if !showKeyAsLabel}
        <span class="cfg-key mono">{field.key}</span>
      {/if}
      {#if field.description}
        <span class="cfg-desc">{field.description}</span>
      {/if}
      {#if src === 'env'}
        <span class="cfg-env-note">Locked by environment variable</span>
      {/if}
    </div>

    <div class="cfg-control">
      {#if field.type === 'boolean'}
        <label class="scrobble-toggle">
          <input
            id={`cfg-${field.key}`}
            type="checkbox"
            checked={Boolean(drafts[field.key])}
            disabled={locked || cfgSaving}
            onchange={(e) => { drafts[field.key] = (e.currentTarget as HTMLInputElement).checked; }}
          />
          <span>{drafts[field.key] ? 'Enabled' : 'Disabled'}</span>
        </label>
      {:else if field.type === 'select'}
        <select
          id={`cfg-${field.key}`}
          class="input"
          value={String(drafts[field.key] ?? '')}
          disabled={locked || cfgSaving}
          onchange={(e) => { drafts[field.key] = (e.currentTarget as HTMLSelectElement).value; }}
        >
          {#if field.nullable}
            <option value="">— Default / None —</option>
          {/if}
          {#each field.options ?? [] as opt}
            <option value={String(opt.value)}>{opt.label}</option>
          {/each}
        </select>
      {:else}
        <input
          id={`cfg-${field.key}`}
          class="input"
          class:mono={field.type === 'number' || field.type === 'float' || field.type === 'list' || field.type === 'secret'}
          type={field.type === 'secret' ? 'password' : 'text'}
          placeholder={field.placeholder ?? ''}
          value={String(drafts[field.key] ?? '')}
          disabled={locked || cfgSaving}
          autocomplete="off"
          spellcheck="false"
          oninput={(e) => { drafts[field.key] = (e.currentTarget as HTMLInputElement).value; }}
        />
      {/if}

      {#if src === 'database' && !locked}
        <button
          type="button"
          class="btn-ghost btn-sm"
          title="Remove SQLite override and revert to config.toml / default"
          disabled={cfgSaving}
          onclick={() => handleResetKey(field.key)}
        >
          Reset
        </button>
      {/if}
    </div>
  </div>
{/snippet}

<div class="settings-page">
  <header class="page-header">
    <h1>Settings</h1>
    {#if headerMeta}<p class="header-meta mono">{headerMeta}</p>{/if}
    <p class="lede">
      Precedence: <span class="mono">Env &gt; Database &gt; config.toml &gt; Defaults</span>.
    </p>
  </header>

  <div class="tabs" role="tablist">
    <button class="tab" class:active={activeTab === 'connections'} onclick={() => switchTab('connections')}>
      <i class="pxi pxi-plug" aria-hidden="true"></i>Connections
    </button>
    <button class="tab" class:active={activeTab === 'general'} onclick={() => switchTab('general')}>
      <i class="pxi pxi-sliders-vertical" aria-hidden="true"></i>General
    </button>
    <button class="tab" class:active={activeTab === 'all'} onclick={() => switchTab('all')}>
      <i class="pxi pxi-gear" aria-hidden="true"></i>All settings
    </button>
  </div>

  <!-- ── General (curated) or All settings (Rust structs) ───────────────────── -->
  {#if activeTab === 'general' || activeTab === 'all'}
    <section class="tab-content narrow">
      {#if cfgError}
        <div class="callout callout-error" role="alert">
          <i class="pxi pxi-square-alert" aria-hidden="true"></i>
          <div class="callout-body"><span>{cfgError}</span></div>
        </div>
      {/if}
      {#if cfgSuccess}
        <div class="callout callout-success" role="status">
          <i class="pxi pxi-check" aria-hidden="true"></i>
          <div class="callout-body"><span>{cfgSuccess}</span></div>
        </div>
      {/if}

      {#if cfgLoading}
        <p class="provider-note provider-loading"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Loading configuration…</p>
      {:else if appSettings}
        <form class="cfg-form" onsubmit={handleSaveConfig}>
          {#if dirtyKeys.length > 0}
            <div class="save-bar">
              <span class="save-bar-text mono">{dirtyKeys.length} unsaved change{dirtyKeys.length === 1 ? '' : 's'}</span>
              <div class="save-bar-actions">
                <button type="button" class="btn-ghost btn-sm" disabled={cfgSaving} onclick={handleDiscardConfig}>Discard</button>
                <button type="submit" class="btn-accent btn-sm" disabled={cfgSaving}>
                  {#if cfgSaving}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Saving…{:else}Save changes{/if}
                </button>
              </div>
            </div>
          {/if}

          {#if activeTab === 'general'}
            {#each GENERAL_SECTIONS as section}
              <div class="provider-panel">
                <div class="provider-head">
                  <h2 class="provider-name">{section.title}</h2>
                </div>
                {#if section.description}
                  <p class="provider-note">{section.description}</p>
                {/if}
                <div class="cfg-fields">
                  {#each section.fields as field (field.key)}
                    {@render fieldRow(field, false)}
                  {/each}
                </div>
              </div>
            {/each}
          {:else}
            <div class="filter-bar">
              <input
                class="input mono"
                type="search"
                placeholder="Filter by key (e.g. slskd, quality, proxy, tagger…)"
                bind:value={allFilter}
              />
            </div>

            {#each filteredStructGroups as group (group.structName)}
              <div class="provider-panel">
                <div class="provider-head">
                  <h2 class="provider-name mono">Config.{group.structName}</h2>
                  <span class="tag">{group.entries.length}</span>
                </div>
                <div class="cfg-fields">
                  {#each group.entries as entry (entry.key)}
                    {@render fieldRow(entry.field, true)}
                  {/each}
                </div>
              </div>
            {/each}
          {/if}

          {#if dirtyKeys.length > 0}
            <div class="save-bar">
              <span class="save-bar-text mono">{dirtyKeys.length} unsaved change{dirtyKeys.length === 1 ? '' : 's'}</span>
              <div class="save-bar-actions">
                <button type="button" class="btn-ghost btn-sm" disabled={cfgSaving} onclick={handleDiscardConfig}>Discard</button>
                <button type="submit" class="btn-accent btn-sm" disabled={cfgSaving}>
                  {#if cfgSaving}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Saving…{:else}Save changes{/if}
                </button>
              </div>
            </div>
          {/if}
        </form>
      {/if}
    </section>
  {/if}

  <!-- ── Connections tab ─────────────────────────────────────────────────────── -->
  {#if activeTab === 'connections'}
    <section class="tab-content narrow">
      <div class="section-head">
        <h2>Streaming &amp; scrobbling accounts</h2>
      </div>
      <p class="lede">
        Connect personal accounts so downloads, liked-songs sync, and scrobbling can use your own access.
      </p>

      <div class="provider-panel">
        <div class="provider-head">
          <h3 class="provider-name">SoundCloud</h3>
          {#if !scLoading}
            <span class="tag" class:tag-success={scStatus?.connected}>
              {scStatus?.connected ? 'Connected' : 'Not connected'}
            </span>
          {/if}
        </div>

        <p class="provider-note">
          Connecting unlocks SoundCloud downloadable originals, often FLAC, plus age and region gated
          tracks. Availability is per track and depends on the uploader enabling downloads.
        </p>

        {#if scError}
          <div class="callout callout-error" role="alert">
            <i class="pxi pxi-square-alert" aria-hidden="true"></i>
            <div class="callout-body"><span>{scError}</span></div>
          </div>
        {/if}
        {#if scSuccess}
          <div class="callout callout-success" role="status">
            <i class="pxi pxi-check" aria-hidden="true"></i>
            <div class="callout-body"><span>{scSuccess}</span></div>
          </div>
        {/if}

        {#if scLoading}
          <p class="provider-note provider-loading"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Loading…</p>
        {:else if scStatus?.connected}
          <p class="provider-note">
            Connected as <strong>{scStatus.username ?? 'unknown account'}</strong>
          </p>
          <p class="provider-note">
            Syncing your likes creates a playlist called SoundCloud Likes and downloads every liked
            track that is not already in your library. It runs as a background task, so you can
            follow it on the Tasks page.
          </p>
          <div class="provider-actions">
            <button class="btn-accent" disabled={scPending} onclick={handleSyncLikes}>
              {#if scPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Working{:else}<i class="pxi pxi-heart" aria-hidden="true"></i>Sync my likes{/if}
            </button>
            <button class="btn-danger" disabled={scPending} onclick={handleDisconnect}>
              {#if scPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Disconnecting{:else}<i class="pxi pxi-unlink" aria-hidden="true"></i>Disconnect{/if}
            </button>
          </div>
        {:else}
          <form class="create-row" onsubmit={handleConnect}>
            <input
              class="input"
              type="password"
              placeholder="Paste your oauth_token cookie value"
              bind:value={scToken}
              disabled={scPending}
              autocomplete="off"
              spellcheck="false"
            />
            <button type="submit" class="btn-accent" disabled={scPending || !scToken.trim()}>
              {#if scPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Connecting{:else}<i class="pxi pxi-link" aria-hidden="true"></i>Connect{/if}
            </button>
          </form>
          <p class="provider-note">
            Where to find it: log in to soundcloud.com, open your browser devtools, go to Application
            or Storage, then Cookies, then soundcloud.com, and copy the value of the oauth_token
            cookie.
          </p>
        {/if}
      </div>

      <div class="provider-panel">
        <div class="provider-head">
          <h3 class="provider-name">Spotify</h3>
          {#if !spaLoading}
            <span class="tag" class:tag-success={spaStatus?.connected}>
              {spaStatus?.connected ? 'Connected' : 'Not connected'}
            </span>
          {/if}
        </div>

        <p class="provider-note">
          Requires Spotify Premium. Connecting authorizes one Spotify session used for everything:
          downloading your Liked Songs directly from Spotify, and reading metadata. Connecting opens
          a browser on the server to authorize (works on a localhost install).
        </p>

        {#if spaError}
          <div class="callout callout-error" role="alert">
            <i class="pxi pxi-square-alert" aria-hidden="true"></i>
            <div class="callout-body"><span>{spaError}</span></div>
          </div>
        {/if}
        {#if spaSuccess}
          <div class="callout callout-success" role="status">
            <i class="pxi pxi-check" aria-hidden="true"></i>
            <div class="callout-body"><span>{spaSuccess}</span></div>
          </div>
        {/if}

        {#if spaLoading}
          <p class="provider-note provider-loading"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Loading…</p>
        {:else}
          <label class="scrobble-toggle">
            <input
              type="checkbox"
              checked={spaStatus?.direct_audio_enabled ?? false}
              disabled={spaPending || spaStatus?.config_override !== null}
              onchange={handleToggleSpotifyDirectAudio}
            />
            <span>Download audio directly with librespot</span>
          </label>
          {#if spaStatus?.config_override !== null && spaStatus?.config_override !== undefined}
            <p class="provider-note">
              Locked by <code>downloader.prefer_spotify_audio = {String(spaStatus.config_override)}</code> in config/env.
            </p>
          {/if}

          {#if spaStatus?.auto_disabled}
            <div class="callout callout-error" role="status">
              <i class="pxi pxi-square-alert" aria-hidden="true"></i>
              <div class="callout-body">
                <span>
                  Automatically turned off during this session because Spotify refused audio keys
                  (<a href="https://github.com/librespot-org/librespot/issues/1649" target="_blank" rel="noopener noreferrer">librespot#1649</a>).
                </span>
              </div>
            </div>
          {:else}
            <div class="callout callout-info">
              <i class="pxi pxi-square-alert" aria-hidden="true"></i>
              <div class="callout-body">
                <span>
                  Disabled by default: most Spotify accounts are affected by legacy DRM audio-key refusals
                  (<a href="https://github.com/librespot-org/librespot/issues/1649" target="_blank" rel="noopener noreferrer">librespot#1649</a>).
                  When disabled, Soundome still uses Spotify for metadata and Liked Songs, and downloads audio through your configured provider chain (slskd, deemix, YouTube). If enabled and an audio-key refusal occurs, it turns off automatically.
                </span>
              </div>
            </div>
          {/if}

          {#if spaStatus?.connected}
            <p class="provider-note">
              Connected as <strong>{spaStatus.username ?? 'your Spotify account'}</strong>
            </p>
            <p class="provider-note">
              Syncing creates a Spotify Liked Songs playlist and downloads every liked track
              not already in your library. It runs as a background task on the Tasks page.
            </p>
            <div class="provider-actions">
              <button class="btn-accent" disabled={spaPending} onclick={handleSpotifyAudioSyncLikes}>
                {#if spaPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Working{:else}<i class="pxi pxi-heart" aria-hidden="true"></i>Sync my Liked Songs{/if}
              </button>
              <button class="btn-danger" disabled={spaPending} onclick={handleSpotifyAudioDisconnect}>
                {#if spaPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Disconnecting{:else}<i class="pxi pxi-unlink" aria-hidden="true"></i>Disconnect{/if}
              </button>
            </div>
          {:else if spaAuthorizing}
            <p class="provider-note">
              Approve in the Spotify tab, then paste the URL it redirects to (it starts with
              <code>http://127.0.0.1:8898/login?code=</code>) here:
            </p>
            <form class="create-row" onsubmit={(e) => { e.preventDefault(); handleSpotifyAudioComplete(); }}>
              <input
                class="input"
                type="text"
                placeholder="http://127.0.0.1:8898/login?code=..."
                bind:value={spaRedirectUrl}
                disabled={spaPending}
              />
              <button type="submit" class="btn-accent" disabled={spaPending || !spaRedirectUrl.trim()}>
                {#if spaPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Connecting{:else}<i class="pxi pxi-check" aria-hidden="true"></i>Complete connection{/if}
              </button>
            </form>
          {:else}
            <div class="provider-actions">
              <button class="btn-accent" disabled={spaPending} onclick={handleSpotifyAudioConnect}>
                {#if spaPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Opening{:else}<i class="pxi pxi-link" aria-hidden="true"></i>Connect Spotify{/if}
              </button>
            </div>
          {/if}
        {/if}
      </div>

      <div class="provider-panel">
        <div class="provider-head">
          <h3 class="provider-name">Last.fm</h3>
          {#if !lfmLoading}
            <span class="tag" class:tag-success={lfmStatus?.connected}>
              {lfmStatus?.connected ? 'Connected' : 'Not connected'}
            </span>
          {/if}
        </div>

        <p class="provider-note">
          Scrobble what you play here to your Last.fm profile. Now-playing and completed plays are
          reported automatically (a play counts after half the track, or 4 minutes).
        </p>

        {#if lfmError}
          <div class="callout callout-error" role="alert">
            <i class="pxi pxi-square-alert" aria-hidden="true"></i>
            <div class="callout-body"><span>{lfmError}</span></div>
          </div>
        {/if}
        {#if lfmSuccess}
          <div class="callout callout-success" role="status">
            <i class="pxi pxi-check" aria-hidden="true"></i>
            <div class="callout-body"><span>{lfmSuccess}</span></div>
          </div>
        {/if}

        {#if lfmLoading}
          <p class="provider-note provider-loading"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Loading…</p>
        {:else if lfmStatus?.connected}
          <p class="provider-note">
            Connected as <strong>{lfmStatus.username ?? 'your account'}</strong>
          </p>
          <label class="scrobble-toggle">
            <input type="checkbox" checked={scrobbleOn} onchange={toggleScrobble} />
            <span>Scrobble what I play</span>
          </label>
          <div class="provider-actions">
            <button class="btn-danger" disabled={lfmPending} onclick={handleLastfmDisconnect}>
              {#if lfmPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Disconnecting{:else}<i class="pxi pxi-unlink" aria-hidden="true"></i>Disconnect{/if}
            </button>
          </div>
        {:else if lfmStatus?.configured}
          {#if lfmToken}
            <p class="provider-note">
              A Last.fm tab should have opened. If it didn't,
              {#if lfmAuthUrl}<a href={lfmAuthUrl} target="_blank" rel="noopener noreferrer">open the authorization page</a>{:else}re-open it{/if}.
              Click <strong>Allow access</strong> there, then finish here.
            </p>
            <div class="provider-actions">
              <button class="btn-accent" disabled={lfmPending} onclick={handleLastfmComplete}>
                {#if lfmPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Finishing{:else}<i class="pxi pxi-check" aria-hidden="true"></i>I've approved, finish{/if}
              </button>
              <button class="btn-ghost" disabled={lfmPending} onclick={clearPending}>Cancel</button>
            </div>
          {:else}
            <div class="provider-actions">
              <button class="btn-accent" disabled={lfmPending} onclick={handleLastfmConnect}>
                {#if lfmPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Opening{:else}<i class="pxi pxi-link" aria-hidden="true"></i>Connect Last.fm{/if}
              </button>
            </div>
          {/if}
        {:else}
          <form class="create-row" onsubmit={handleLastfmCredentials}>
            <input class="input" type="text" placeholder="API key" bind:value={lfmKey} disabled={lfmPending} autocomplete="off" spellcheck="false" />
            <input class="input" type="password" placeholder="Shared secret" bind:value={lfmSecret} disabled={lfmPending} autocomplete="off" spellcheck="false" />
            <button type="submit" class="btn-accent" disabled={lfmPending || !lfmKey.trim() || !lfmSecret.trim()}>
              {#if lfmPending}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Saving{:else}<i class="pxi pxi-link" aria-hidden="true"></i>Save{/if}
            </button>
          </form>
          <p class="provider-note">
            Create a free API account at
            <a href="https://www.last.fm/api/account/create" target="_blank" rel="noopener noreferrer">last.fm/api/account/create</a>
            to get an API key and shared secret.
          </p>
        {/if}
      </div>

      <div class="section-head">
        <h2>Download services</h2>
      </div>
      <p class="lede">
        Self-hosted download daemons used in your provider chain.
      </p>

      {#if cfgError}
        <div class="callout callout-error" role="alert">
          <i class="pxi pxi-square-alert" aria-hidden="true"></i>
          <div class="callout-body"><span>{cfgError}</span></div>
        </div>
      {/if}
      {#if cfgSuccess}
        <div class="callout callout-success" role="status">
          <i class="pxi pxi-check" aria-hidden="true"></i>
          <div class="callout-body"><span>{cfgSuccess}</span></div>
        </div>
      {/if}

      {#if cfgLoading}
        <p class="provider-note provider-loading"><i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Loading services…</p>
      {:else if appSettings}
        <form class="cfg-form" onsubmit={handleSaveConfig}>
          {#if dirtyKeys.length > 0}
            <div class="save-bar">
              <span class="save-bar-text mono">{dirtyKeys.length} unsaved change{dirtyKeys.length === 1 ? '' : 's'}</span>
              <div class="save-bar-actions">
                <button type="button" class="btn-ghost btn-sm" disabled={cfgSaving} onclick={handleDiscardConfig}>Discard</button>
                <button type="submit" class="btn-accent btn-sm" disabled={cfgSaving}>
                  {#if cfgSaving}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Saving…{:else}Save changes{/if}
                </button>
              </div>
            </div>
          {/if}

          {#each CONNECTION_SERVICE_SECTIONS as section}
            <div class="provider-panel">
              <div class="provider-head">
                <h3 class="provider-name">{section.title}</h3>
              </div>
              {#if section.description}
                <p class="provider-note">{section.description}</p>
              {/if}
              <div class="cfg-fields">
                {#each section.fields as field (field.key)}
                  {@render fieldRow(field, false)}
                {/each}
              </div>
            </div>
          {/each}

          {#if dirtyKeys.length > 0}
            <div class="save-bar">
              <span class="save-bar-text mono">{dirtyKeys.length} unsaved change{dirtyKeys.length === 1 ? '' : 's'}</span>
              <div class="save-bar-actions">
                <button type="button" class="btn-ghost btn-sm" disabled={cfgSaving} onclick={handleDiscardConfig}>Discard</button>
                <button type="submit" class="btn-accent btn-sm" disabled={cfgSaving}>
                  {#if cfgSaving}<i class="pxi pxi-loader pxi-spin" aria-hidden="true"></i>Saving…{:else}Save changes{/if}
                </button>
              </div>
            </div>
          {/if}
        </form>
      {/if}
    </section>
  {/if}
</div>

<style>
  .settings-page {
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
  .header-meta {
    margin: 0;
    font-size: 12px;
    color: var(--muted-2);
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

  /* ── Dynamic Config Form ─────────────────────────────────────────────── */
  .cfg-form {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .filter-bar {
    display: flex;
  }
  .filter-bar .input {
    width: 100%;
  }
  .save-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 16px;
    border: 1px solid var(--accent);
    border-radius: var(--radius-card);
    background: color-mix(in srgb, var(--accent) 8%, var(--surface));
  }
  .save-bar-text {
    font-size: 12px;
    color: var(--text-bright);
  }
  .save-bar-actions {
    display: flex;
    gap: 8px;
  }
  .cfg-fields {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-soft);
  }
  .cfg-row {
    display: grid;
    grid-template-columns: minmax(14rem, 1fr) minmax(14rem, 1.2fr);
    align-items: start;
    gap: 12px 20px;
    padding: 12px 0;
    border-bottom: 1px solid var(--border-soft);
  }
  .cfg-row:last-child { border-bottom: 0; padding-bottom: 0; }
  .cfg-meta {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .cfg-label {
    font-size: 14px;
    font-weight: 500;
    color: var(--text-bright);
    overflow-wrap: anywhere;
  }
  .cfg-badges {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }
  .cfg-key {
    font-size: 11px;
    color: var(--muted-2);
    overflow-wrap: anywhere;
  }
  .cfg-desc {
    font-size: 12px;
    line-height: 1.4;
    color: var(--muted);
  }
  .cfg-env-note {
    font-size: 11px;
    color: var(--accent);
  }
  .cfg-control {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .cfg-control .input { flex: 1; min-width: 0; }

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
    font-size: 10px;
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
  .tag-db {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent);
  }
  .tag-env {
    border-color: color-mix(in srgb, var(--success) 45%, transparent);
    background: color-mix(in srgb, var(--success) 12%, transparent);
    color: var(--success);
  }
  .tag-file {
    border-color: var(--border-strong);
    color: var(--text);
  }
  .tag-warn {
    border-color: color-mix(in srgb, var(--error) 35%, transparent);
    color: var(--error);
  }

  /* ── Providers ───────────────────────────────────────────────────────── */
  .create-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .create-row .input { flex: 1; }
  .provider-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 20px;
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
  }
  .provider-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  .provider-name {
    margin: 0;
    font-size: 16px;
    line-height: 1.35;
  }
  .provider-note {
    margin: 0;
    max-width: 68ch;
    font-size: 14px;
    line-height: 1.5;
    color: var(--muted);
  }
  .provider-note strong {
    font-weight: 600;
    color: var(--text-bright);
  }
  .provider-note a { color: var(--accent); }
  .provider-note a:hover { color: var(--accent-2); }
  .provider-loading {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .provider-loading .pxi { font-size: 16px; color: var(--muted-2); }
  .provider-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .scrobble-toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 36px;
    font-size: 14px;
    color: var(--text);
    cursor: pointer;
  }
  .scrobble-toggle input {
    width: auto;
    margin: 0;
    cursor: pointer;
  }

  @media (max-width: 860px), (hover: none) and (pointer: coarse) {
    .page-header h1 { font-size: 28px; }
    .tab { flex-shrink: 0; }
    .cfg-row { grid-template-columns: 1fr; gap: 8px; }
    .create-row { flex-direction: column; align-items: stretch; }
    .create-row .input { flex: 0 0 auto; width: 100%; }
    .provider-panel { padding: 16px; }
    .provider-head { flex-wrap: wrap; }
    .scrobble-toggle { min-height: 44px; }
    .provider-note { overflow-wrap: anywhere; }
  }
</style>
