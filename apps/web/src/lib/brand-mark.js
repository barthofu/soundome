// The Soundome mark: an open acoustic dome crossed by a surging sine wave
// (H2 · Jaillissement vif). Geometry fills the 64x64 viewBox cleanly so the
// mark stays large and crisp even at 16px. Shared by BrandMark.svelte and
// scripts/generate-all-icons.mjs.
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
  domeArc: { d: 'M8 42 A24 24 0 0 1 43 19', strokeWidth: 6.5 },
  wave: {
    d: 'M7 47 C15 47 18 32 25.5 32 C33 32 35 50 42.5 48 C50 46 53 31 58 19',
    strokeWidth: 5.2,
  },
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
  const { domeArc, wave } = BRAND_MARK
  const bgRect = bg ? `<rect width="${size}" height="${size}" rx="${radius}" fill="${bg}"/>` : ''
  const transform = padding === 0 && scale === 1 ? '' : ` transform="translate(${padding} ${padding}) scale(${scale})"`

  if (adaptive) {
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" fill="none">
  <style>
    .accent-stroke { stroke: ${BRAND_COLORS.accent}; }
    .fg-stroke { stroke: ${BRAND_COLORS.fg}; }
    @media (prefers-color-scheme: light) {
      .accent-stroke { stroke: ${BRAND_COLORS.lightAccent}; }
      .fg-stroke { stroke: ${BRAND_COLORS.lightFg}; }
    }
  </style>
  <g${transform}>
    <path class="accent-stroke" d="${domeArc.d}" stroke-width="${domeArc.strokeWidth}" stroke-linecap="round"/>
    <path class="fg-stroke" d="${wave.d}" stroke-width="${wave.strokeWidth}" stroke-linecap="round" stroke-linejoin="round"/>
  </g>
</svg>`
  }

  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" fill="none">
  ${bgRect ? `${bgRect}\n  ` : ''}<g${transform}>
    <path d="${domeArc.d}" stroke="${accent}" stroke-width="${domeArc.strokeWidth}" stroke-linecap="round"/>
    <path d="${wave.d}" stroke="${fg}" stroke-width="${wave.strokeWidth}" stroke-linecap="round" stroke-linejoin="round"/>
  </g>
</svg>`
}
