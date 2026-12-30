import type { Theme } from './theme.svelte';

// Albums, tracks, artists, and playlists without artwork get a deterministic
// pixel sprite: a left-right symmetric 11×11 glyph on a 15×15 near-neutral
// field, ordered-dithered from one hue to another top to bottom. Color lives in
// the glyph; the field only carries a ~4% tint of the top hue.
// Each palette entry is [top hue, bottom hue, field].
const PALETTES: Record<Theme, ReadonlyArray<readonly [string, string, string]>> = {
  dark: [
    ['#44cfff', '#a86af4', '#0d1316'],
    ['#44cfff', '#a86af4', '#110f15'],
    ['#3b6cff', '#44cfff', '#0d0f16'],
    ['#b885ff', '#3b6cff', '#110f15'],
    ['#4ade80', '#44cfff', '#0e1311'],
    ['#a86af4', '#f4644a', '#110f15'],
  ],
  light: [
    ['#0778ad', '#7438dc', '#edf2f4'],
    ['#0778ad', '#7438dc', '#f2eff6'],
    ['#2347c9', '#0778ad', '#eef0f5'],
    ['#6d3fd0', '#2347c9', '#f2eff6'],
    ['#15803d', '#0778ad', '#eef2f0'],
    ['#7438dc', '#c93a22', '#f2eff6'],
  ],
  nord: [
    ['#88c0d0', '#81a1c1', '#282e39'],
    ['#8fbcbb', '#5e81ac', '#29303b'],
    ['#88c0d0', '#b48ead', '#2c303c'],
    ['#a3be8c', '#88c0d0', '#293138'],
    ['#ebcb8b', '#d08770', '#2e3139'],
    ['#b48ead', '#bf616a', '#2d2f3a'],
  ],
  poimandres: [
    ['#5de4c7', '#89ddff', '#161b24'],
    ['#89ddff', '#add7ff', '#161a26'],
    ['#5de4c7', '#f087bd', '#181a25'],
    ['#add7ff', '#d0679d', '#191a26'],
    ['#5fb3a1', '#fffac2', '#171c23'],
    ['#f087bd', '#89ddff', '#1b1a25'],
  ],
  'github-legacy': [
    ['#0366d6', '#6f42c1', '#eef3f9'],
    ['#2188ff', '#0366d6', '#edf4fc'],
    ['#22863a', '#0366d6', '#eef6f0'],
    ['#6f42c1', '#cb2431', '#f3eff7'],
    ['#e36209', '#b08800', '#faf2ec'],
    ['#0366d6', '#22863a', '#eef4f8'],
  ],
  discord: [
    ['#5865f2', '#00a8fc', '#292b36'],
    ['#7983f5', '#5865f2', '#2b2c36'],
    ['#00a8fc', '#23a55a', '#273035'],
    ['#5865f2', '#eb459e', '#2d2934'],
    ['#23a55a', '#f0b232', '#2a302d'],
    ['#f0b232', '#f23f43', '#312c2b'],
  ],
  spotify: [
    ['#1ed760', '#1db954', '#101813'],
    ['#1db954', '#2e77d0', '#101618'],
    ['#1ed760', '#f59b23', '#151810'],
    ['#2e77d0', '#af2896', '#141219'],
    ['#f59b23', '#f15e6c', '#191312'],
    ['#1db954', '#509bf5', '#101616'],
  ],
  'soundcloud-dark': [
    ['#ff5500', '#ff7733', '#1a130f'],
    ['#ff7733', '#f5b04a', '#1a1510'],
    ['#ff5500', '#f4554a', '#1a1110'],
    ['#ff8800', '#ff3300', '#1a140f'],
    ['#4ade80', '#ff7733', '#121814'],
    ['#ff5500', '#a86af4', '#181218'],
  ],
  aura: [
    ['#a277ff', '#61ffca', '#171521'],
    ['#61ffca', '#82e2ff', '#14191f'],
    ['#a277ff', '#f694ff', '#1a1521'],
    ['#ffca85', '#ff6767', '#1d1618'],
    ['#82e2ff', '#a277ff', '#161622'],
    ['#61ffca', '#ffca85', '#17191a'],
  ],
  catppuccin: [
    ['#cba6f7', '#89dceb', '#1f1e2e'],
    ['#89b4fa', '#cba6f7', '#1e2030'],
    ['#a6e3a1', '#94e2d5', '#1d2428'],
    ['#fab387', '#f38ba8', '#241e26'],
    ['#f9e2af', '#fab387', '#232025'],
    ['#f5c2e7', '#b4befe', '#221e2e'],
  ],
  github: [
    ['#2f81f7', '#58a6ff', '#0f1620'],
    ['#58a6ff', '#a371f7', '#131522'],
    ['#3fb950', '#2f81f7', '#0f1a16'],
    ['#a371f7', '#f778ba', '#191420'],
    ['#d29922', '#f78166', '#1b1612'],
    ['#2f81f7', '#3fb950', '#0f181a'],
  ],
  vercel: [
    ['#0070f3', '#50e3c2', '#0a1116'],
    ['#3291ff', '#0070f3', '#0a0e16'],
    ['#50e3c2', '#46a758', '#0a1411'],
    ['#7928ca', '#ff0080', '#140a14'],
    ['#f5a623', '#ee0000', '#160e0a'],
    ['#ededed', '#666666', '#111111'],
  ],
  mono: [
    ['#ffffff', '#a3a3a3', '#161616'],
    ['#e5e5e5', '#737373', '#141414'],
    ['#d4d4d4', '#525252', '#131313'],
    ['#f5f5f5', '#8a8a8a', '#151515'],
    ['#bdbdbd', '#666666', '#141414'],
    ['#ffffff', '#737373', '#121212'],
  ],
  glassy: [
    ['#ffffff', '#a3a3a3', '#141414'],
    ['#f5f5f5', '#737373', '#121212'],
    ['#e5e5e5', '#8a8a8a', '#151515'],
    ['#d4d4d4', '#525252', '#111111'],
    ['#ffffff', '#737373', '#131313'],
    ['#e5e5e5', '#a3a3a3', '#161616'],
  ],
  'glassy-light': [
    ['#111111', '#737373', '#ededef'],
    ['#171717', '#525252', '#f0f0f2'],
    ['#262626', '#8a8a8a', '#ebebed'],
    ['#0a0a0a', '#525252', '#f2f2f4'],
    ['#404040', '#111111', '#ededef'],
    ['#171717', '#a3a3a3', '#efeff1'],
  ],
};

// 4×4 Bayer matrix: the ordered-dither thresholds behind the retro gradient.
const BAYER = [
  [0, 8, 2, 10],
  [12, 4, 14, 6],
  [3, 11, 1, 9],
  [15, 7, 13, 5],
];

const FIELD = 15;
const GLYPH = 11;
const INSET = (FIELD - GLYPH) / 2;
const HALF = Math.ceil(GLYPH / 2);
const CACHE_LIMIT = 1200;
const cache = new Map<string, string>();

/** FNV-1a string hash feeding a mulberry32 generator: same seed, same sprite. */
function seededRandom(seed: string): () => number {
  let state = 0x811c9dc5;
  for (let i = 0; i < seed.length; i++) {
    state ^= seed.charCodeAt(i);
    state = Math.imul(state, 0x01000193);
  }
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Sprite seed for a library track: its album's when it has one, so a track and its album share a cover. */
export function trackCoverSeed(track: { id: number; album: { id: number | null } | null }): string {
  return track.album?.id != null ? `album:${track.album.id}` : `track:${track.id}`;
}

/**
 * Data URL for the sprite of `seed` (e.g. `album:42`) in `theme`.
 * Render it with `image-rendering: pixelated` at any size.
 */
export function pixelCover(seed: string, theme: Theme): string {
  const key = `${theme}|${seed}`;
  const cached = cache.get(key);
  if (cached) return cached;

  const random = seededRandom(seed);
  const palettes = PALETTES[theme];
  const [top, bottom, field] = palettes[Math.floor(random() * palettes.length)];

  // Fill the left half, densest toward the vertical axis, then mirror it.
  const half: boolean[][] = [];
  for (let y = 0; y < GLYPH; y++) {
    const row: boolean[] = [];
    for (let x = 0; x < HALF; x++) {
      const depth = Math.min(x, y, GLYPH - 1 - y, 2);
      row.push(random() < 0.42 + 0.12 * depth);
    }
    half.push(row);
  }

  let topPath = '';
  let bottomPath = '';
  for (let y = 0; y < GLYPH; y++) {
    const blend = (y + 0.5) / GLYPH;
    for (let x = 0; x < GLYPH; x++) {
      if (!half[y][x < HALF ? x : GLYPH - 1 - x]) continue;
      const px = x + INSET;
      const py = y + INSET;
      const cell = `M${px} ${py}h1v1h-1z`;
      if ((BAYER[py % 4][px % 4] + 0.5) / 16 < blend) bottomPath += cell;
      else topPath += cell;
    }
  }

  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${FIELD} ${FIELD}" shape-rendering="crispEdges">` +
    `<rect width="${FIELD}" height="${FIELD}" fill="${field}"/>` +
    `<path fill="${top}" d="${topPath}"/><path fill="${bottom}" d="${bottomPath}"/></svg>`;
  const url = `data:image/svg+xml,${encodeURIComponent(svg)}`;

  if (cache.size >= CACHE_LIMIT) cache.delete(cache.keys().next().value!);
  cache.set(key, url);
  return url;
}

const MASK_CELLS = 40;
let fadeMask: string | undefined;

/**
 * A radial fade rendered as an ordered dither: solid in the middle, dissolving
 * into scattered pixels toward the edge. Used as a CSS mask so a glow breaks
 * up like the sprites instead of blurring. Same for every cover, so built once.
 */
export function ditherFadeMask(): string {
  if (fadeMask) return fadeMask;
  const center = MASK_CELLS / 2;
  const solid = MASK_CELLS * 0.3; // fully on inside this radius (under the art)
  const edge = MASK_CELLS * 0.5;
  let path = '';
  for (let y = 0; y < MASK_CELLS; y++) {
    for (let x = 0; x < MASK_CELLS; x++) {
      const distance = Math.hypot(x + 0.5 - center, y + 0.5 - center);
      const fade = Math.min(1, Math.max(0, (distance - solid) / (edge - solid)));
      if ((BAYER[y % 4][x % 4] + 0.5) / 16 >= fade) path += `M${x} ${y}h1v1h-1z`;
    }
  }
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${MASK_CELLS} ${MASK_CELLS}" shape-rendering="crispEdges">` +
    `<path fill="#fff" d="${path}"/></svg>`;
  fadeMask = `data:image/svg+xml,${encodeURIComponent(svg)}`;
  return fadeMask;
}
