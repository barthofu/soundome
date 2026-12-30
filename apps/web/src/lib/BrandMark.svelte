<script lang="ts">
  import { BRAND_MARK, BRAND_VIEWBOX } from './brand-mark.js';

  let { size = 28 }: { size?: number } = $props();
  const { domeArc, wave } = BRAND_MARK;
</script>

<svg
  class="brand-mark"
  viewBox={BRAND_VIEWBOX}
  width={size}
  height={size}
  fill="none"
  aria-hidden="true"
  focusable="false"
>
  <path class="accent-stroke" d={domeArc.d} stroke-width={domeArc.strokeWidth} stroke-linecap="round" />
  <path
    class="fg-stroke"
    d={wave.d}
    stroke-width={wave.strokeWidth}
    stroke-linecap="round"
    stroke-linejoin="round"
  />
</svg>

<style>
  .brand-mark { display: block; flex: none; }
  .accent-stroke { stroke: var(--accent); }
  .fg-stroke { stroke: var(--text-bright); }
  @media (forced-colors: active) {
    .accent-stroke, .fg-stroke { stroke: CanvasText; }
  }
</style>
