// The Soundome mark: two concentric acoustic arcs over a horizon line with a
// central core (A1 · Fidèle). Geometry is scaled to fill the 64x64 viewBox with
// minimal outer margin so the mark stays crisp and large even at 16px.
// Shared by BrandMark.svelte and scripts/generate-all-icons.mjs.
export const BRAND_VIEWBOX_SIZE = 64
export const BRAND_VIEWBOX = `0 0 ${BRAND_VIEWBOX_SIZE} ${BRAND_VIEWBOX_SIZE}`

export const BRAND_COLORS = {
  ground: '#000000',
  accent: '#a86af4',
  fg: '#fafafa',
  lightAccent: '#7438dc',
  lightFg: '#0a0a0a',
}

export const BRAND_MARK = {
  outerArc: { d: 'M6 41 A26 26 0 0 1 58 41', strokeWidth: 6.5 },
  innerArc: { d: 'M17 41 A15 15 0 0 1 47 41', strokeWidth: 5.5 },
  core: { cx: 32, cy: 40.5, r: 4.6 },
  horizon: { x1: 5, y1: 49.5, x2: 59, y2: 49.5, strokeWidth: 3.5, opacity: 0.45 },
}

/**
 * Renders the Soundome mark as a standalone SVG string.
 * @param {object} [opts]
 * @param {number} [opts.size=64]
 * @param {string} [opts.accent=BRAND_COLORS.accent]
 * @param {string} [opts.fg=BRAND_COLORS.fg]
 * @param {string | null} [opts.bg=BRAND_COLORS.ground] - pass null for transparent
 * @param {number} [opts.radius=0]
 * @param {number} [opts.padding=0] - inner padding in output pixels
 * @param {boolean} [opts.adaptive=false] - adapt colors for light/dark tabs (for transparent favicon.svg)
 * @returns {string}
 */
export function renderBrandMarkSvg({
  size = BRAND_VIEWBOX_SIZE,
  accent = BRAND_COLORS.accent,
  fg = BRAND_COLORS.fg,
  bg = BRAND_COLORS.ground,
  radius = 0,
  padding = 0,
  adaptive = false,
} = {}) {
  const inner = size - padding * 2
  const scale = inner / BRAND_VIEWBOX_SIZE
  const { outerArc, innerArc, core, horizon } = BRAND_MARK
  const bgRect = bg ? `<rect width="${size}" height="${size}" rx="${radius}" fill="${bg}"/>` : ''
  const transform = padding === 0 && scale === 1 ? '' : ` transform="translate(${padding} ${padding}) scale(${scale})"`

  if (adaptive) {
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" fill="none">
  <style>
    .accent-stroke { stroke: ${BRAND_COLORS.accent}; }
    .fg-stroke { stroke: ${BRAND_COLORS.fg}; }
    .accent-fill { fill: ${BRAND_COLORS.accent}; }
    @media (prefers-color-scheme: light) {
      .accent-stroke { stroke: ${BRAND_COLORS.lightAccent}; }
      .fg-stroke { stroke: ${BRAND_COLORS.lightFg}; }
      .accent-fill { fill: ${BRAND_COLORS.lightAccent}; }
    }
  </style>
  <g${transform}>
    <path class="accent-stroke" d="${outerArc.d}" stroke-width="${outerArc.strokeWidth}" stroke-linecap="round"/>
    <path class="fg-stroke" d="${innerArc.d}" stroke-width="${innerArc.strokeWidth}" stroke-linecap="round"/>
    <circle class="accent-fill" cx="${core.cx}" cy="${core.cy}" r="${core.r}"/>
    <line class="fg-stroke" x1="${horizon.x1}" y1="${horizon.y1}" x2="${horizon.x2}" y2="${horizon.y2}" stroke-width="${horizon.strokeWidth}" stroke-linecap="round" opacity="${horizon.opacity}"/>
  </g>
</svg>`
  }

  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" fill="none">
  ${bgRect ? `${bgRect}\n  ` : ''}<g${transform}>
    <path d="${outerArc.d}" stroke="${accent}" stroke-width="${outerArc.strokeWidth}" stroke-linecap="round"/>
    <path d="${innerArc.d}" stroke="${fg}" stroke-width="${innerArc.strokeWidth}" stroke-linecap="round"/>
    <circle cx="${core.cx}" cy="${core.cy}" r="${core.r}" fill="${accent}"/>
    <line x1="${horizon.x1}" y1="${horizon.y1}" x2="${horizon.x2}" y2="${horizon.y2}" stroke="${fg}" stroke-width="${horizon.strokeWidth}" stroke-linecap="round" opacity="${horizon.opacity}"/>
  </g>
</svg>`
}
