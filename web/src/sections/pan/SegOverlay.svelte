<script lang="ts">
  // What SAM 3 found, drawn over the loupe (goodlux, 2026-11-15: to see
  // what SAM 3 sees, and so check it by eye). The drawing has the image's
  // own pixel size as its coordinate space and fits the frame the way the
  // image does, so an outline lands on the thing it outlines at any size.
  import type { Regions } from './api'
  import { labelHue, SEG_BUSY } from './api'

  interface Props {
    regions: Regions
    /** A noun the panel is pointing at: drawn strong, the rest faint. */
    hover: string | null
    /** A noun the panel has picked: only it is drawn. */
    only: string | null
  }
  let { regions, hover, only }: Props = $props()

  const w = $derived(regions.width ?? 0)
  const h = $derived(regions.height ?? 0)
  // Labels are sized against the image, so they stay readable on a big
  // image without swamping a small one.
  const fs = $derived(Math.max(w, h) / 70)
  const shown = $derived(regions.regions.filter((r) => !only || r.label === only))
  let over = $state<string | null>(null)
  const focus = $derived(over ? (regions.regions.find((r) => r.id === over)?.label ?? null) : hover)
  // On a busy image the labels bury the picture: past this many, only the
  // noun pointed at or picked is labelled; the outlines stay.
  const BUSY = SEG_BUSY
  const labelAll = $derived(shown.length <= BUSY)
</script>

{#if w && h}
  <svg class="seg" viewBox="0 0 {w} {h}" preserveAspectRatio="xMidYMid meet" role="img" aria-label="SAM 3 regions">
    {#each shown as r (r.id)}
      {@const hue = labelHue(r.label)}
      {@const dim = !!focus && r.label !== focus}
      {@const pts = r.polygon.map((p) => p.join(',')).join(' ')}
      <g class:dim class:on={over === r.id} style="--c: hsl({hue} 90% 62%)">
        <polygon
          points={pts}
          role="presentation"
          onpointerenter={() => (over = r.id)}
          onpointerleave={() => over === r.id && (over = null)}
        ></polygon>
        {#if r.bbox && (labelAll || r.label === focus || r.label === only || over === r.id)}
          <text x={r.bbox[0] + fs * 0.2} y={r.bbox[1] + fs} font-size={fs}>
            {r.label}{#if r.score != null}&nbsp;{r.score.toFixed(2)}{/if}
          </text>
        {/if}
      </g>
    {/each}
  </svg>
{/if}

<style>
  .seg {
    position: absolute;
    inset: 12px;
    width: calc(100% - 24px);
    height: calc(100% - 24px);
    pointer-events: none;
  }
  polygon {
    fill: var(--c);
    fill-opacity: 0.1;
    stroke: var(--c);
    stroke-width: 1.5px;
    vector-effect: non-scaling-stroke;
    pointer-events: all;
    cursor: crosshair;
  }
  text {
    fill: var(--c);
    font-family: var(--mono);
    paint-order: stroke;
    stroke: rgba(0, 0, 0, 0.85);
    stroke-width: 3px;
    vector-effect: non-scaling-stroke;
    pointer-events: none;
  }
  g.dim polygon { fill-opacity: 0; stroke-opacity: 0.22; }
  g.dim text { opacity: 0.2; }
  g.on polygon { fill-opacity: 0.3; stroke-width: 2.5px; }
</style>
