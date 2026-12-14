<script lang="ts">
  // The videos of a store or a video set, newest first: each clip's still,
  // its length, and on hover the clip itself, playing silently. Showing, not
  // watching: the Pan section is where a clip is found and placed, and a
  // video app of its own is where it is watched (per goodlux).
  // A store holds tens of videos, not 200,000, so every cell exists.
  import type { Video } from './api'
  import { thumbUrl, mediaUrl } from './api'
  import { length } from './format'
  import Badge from './Badge.svelte'

  interface Props {
    videos: Video[]
    cursor: number
    size: number
    onpick: (i: number) => void
    onopen: (i: number) => void
    cols?: number
  }
  let { videos, cursor, size, onpick, onopen, cols = $bindable(1) }: Props = $props()

  let width = $state(0)
  let hover = $state<number | null>(null)
  const GAP = 6
  $effect(() => {
    cols = Math.max(1, Math.floor((width - GAP) / (size + GAP)))
  })

  // The cursor's cell is found in the grid when needed, not kept per cell:
  // Svelte chains one teardown per bound element, and a store with ten
  // thousand clips overflowed the stack every time the list was replaced,
  // which stopped the videos refreshing.
  let grid = $state<HTMLElement | null>(null)
  $effect(() => {
    void videos
    ;(grid?.children[cursor] as HTMLElement | undefined)?.scrollIntoView({ block: 'nearest' })
  })
</script>

<div class="grid" bind:this={grid} bind:clientWidth={width} style="--cols:{cols}">
  {#each videos as v, i (v.id)}
    <button
      class="cell"
      class:on={i === cursor}
      class:rejected={v.flag < 0}
      onclick={() => onpick(i)}
      ondblclick={() => onopen(i)}
      onmouseenter={() => (hover = i)}
      onmouseleave={() => (hover = hover === i ? null : hover)}
      tabindex="-1"
      title={v.id}
    >
      {#if hover === i}
        <video src={mediaUrl(v.id)} poster={thumbUrl(v.id)} autoplay muted loop playsinline preload="none"></video>
      {:else}
        <img src={thumbUrl(v.id)} alt="" loading="lazy" decoding="async" draggable="false" />
      {/if}
      <Badge rating={v.rating} flag={v.flag} />
      {#if v.duration != null}<span class="len">▶ {length(v.duration)}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .grid {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    background: var(--stage);
    display: grid;
    grid-template-columns: repeat(var(--cols), 1fr);
    gap: 6px;
    padding: 6px;
    align-content: start;
  }
  .cell {
    position: relative;
    padding: 0;
    border: 0;
    background: var(--stage-cell);
    aspect-ratio: 1;
    outline: 2px solid transparent;
    outline-offset: 1px;
  }
  .cell:hover { background: var(--stage-cell); }
  .cell.on { outline-color: var(--stage-ink); }
  .cell img, .cell video { width: 100%; height: 100%; object-fit: contain; display: block; }
  .cell.rejected img { opacity: 0.28; }
  .len {
    position: absolute;
    right: 4px;
    bottom: 4px;
    font-size: 0.68rem;
    padding: 0 0.3rem;
    background: rgba(0, 0, 0, 0.6);
    color: #fff;
    font-family: var(--mono);
  }
</style>
