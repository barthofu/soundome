<script lang="ts">
  import { BRAND_MARK, BRAND_VIEWBOX } from './brand-mark.js';

  let { size = 28 }: { size?: number } = $props();
  const { outerArc, innerArc, core, horizon } = BRAND_MARK;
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
  <path class="accent-stroke" d={outerArc.d} stroke-width={outerArc.strokeWidth} stroke-linecap="round" />
  <path class="fg-stroke" d={innerArc.d} stroke-width={innerArc.strokeWidth} stroke-linecap="round" />
  <circle class="accent-fill" cx={core.cx} cy={core.cy} r={core.r} />
  <line
    class="fg-stroke"
    x1={horizon.x1}
    y1={horizon.y1}
    x2={horizon.x2}
    y2={horizon.y2}
    stroke-width={horizon.strokeWidth}
    stroke-linecap="round"
    opacity={horizon.opacity}
  />
</svg>

<style>
  .brand-mark { display: block; flex: none; }
  .accent-stroke { stroke: var(--accent); }
  .fg-stroke { stroke: var(--text-bright); }
  .accent-fill { fill: var(--accent); }
  @media (forced-colors: active) {
    .accent-stroke, .fg-stroke { stroke: CanvasText; }
    .accent-fill { fill: CanvasText; }
  }
</style>
