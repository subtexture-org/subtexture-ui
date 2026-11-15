<script lang="ts">
  // SAM 3 in the right panel, under the image's name so it never moves:
  // each noun it was asked to find and how many of it were found, so a miss is as visible as a hit. Pointing at a noun
  // lights its outlines on the loupe; clicking it shows that noun alone.
  import type { Regions } from './api'
  import { labelHue } from './api'
  import Section from './Section.svelte'

  interface Props {
    on: boolean
    regions: Regions | null
    loading: boolean
    error: string | null
    only: string | null
    /** Past this many regions the overlay labels only the word in focus. */
    busy: number
    onhover: (label: string | null) => void
    onsolo: (label: string | null) => void
  }
  let { on, regions, loading, error, only, busy, onhover, onsolo }: Props = $props()

  interface Noun { label: string; n: number; lo: number | null; best: number | null; asked: boolean }
  function range(x: Noun): string {
    if (x.best == null) return ''
    const lo = (x.lo ?? x.best).toFixed(2)
    const hi = x.best.toFixed(2)
    return lo === hi ? hi : `${lo}–${hi}`
  }
  const nouns = $derived.by<Noun[]>(() => {
    if (!regions) return []
    const by = new Map<string, Noun>()
    for (const a of regions.asked) by.set(a, { label: a, n: 0, lo: null, best: null, asked: true })
    for (const r of regions.regions) {
      const x = by.get(r.label) ?? { label: r.label, n: 0, lo: null, best: null, asked: false }
      x.n++
      if (r.score != null && (x.best == null || r.score > x.best)) x.best = r.score
      if (r.score != null && (x.lo == null || r.score < x.lo)) x.lo = r.score
      by.set(r.label, x)
    }
    // Found first, most first; then what was asked for and not found.
    return [...by.values()].sort((a, b) => b.n - a.n || a.label.localeCompare(b.label))
  })
</script>

<Section key="sam3" title="SAM 3" aside={!on ? 'off' : regions?.segmented ? `${regions.regions.length} regions` : null} closed>
  {#if !on}
    <p class="empty">The overlay is off. Turn it on with SAM 3 overlay at the top, or S.</p>
  {:else if error}
    <p class="warn">{error}</p>
  {:else if !regions}
    <p class="empty">{loading ? 'asking pand…' : ''}</p>
  {:else if !regions.segmented}
    <p class="empty">SAM 3 has not looked at this image yet.</p>
  {:else}
    <p class="meta">
      Pan asks SAM 3 to find each object the caption model listed, plus person and face. Each row: how many it found,
      and the range of its confidence scores (0 to 1; below {regions.min_confidence ?? 0.4} is thrown away).
      {#if regions.regions.length > busy}Too many to label at once: point at a word to label it.{/if}
    </p>
    <ul onpointerleave={() => onhover(null)}>
      {#each nouns as x (x.label)}
        <li>
          <button
            class:none={!x.n}
            class:solo={only === x.label}
            disabled={!x.n}
            onpointerenter={() => x.n && onhover(x.label)}
            onclick={() => onsolo(only === x.label ? null : x.label)}
            title={x.n ? (only === x.label ? 'show every word again' : `show only ${x.label}`) : 'asked for, none found'}
          >
            <span class="dot" style="background: hsl({labelHue(x.label)} 90% 62%)"></span>
            <span class="l">{x.label}</span>
            <span class="n">
              {#if x.n}{x.n} found<span class="s">&nbsp;· {range(x)}</span>{:else}asked, none found{/if}
            </span>
          </button>
        </li>
      {/each}
    </ul>
    {#if only}<button class="more" onclick={() => onsolo(null)}>show every word</button>{/if}
  {/if}
</Section>

<style>
  .meta { font-size: 0.72rem; color: var(--ink-faint); margin: 0 0 0.3rem; }
  ul { list-style: none; margin: 0; padding: 0; }
  li button {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    width: 100%;
    border: 0;
    background: none;
    padding: 0.12rem 0.3rem;
    font-size: 0.76rem;
    text-align: left;
  }
  li button:hover:not(:disabled) { background: var(--paper-tint); color: var(--ink); }
  li button.solo { background: var(--sel); color: var(--sel-ink); }
  li button.none { color: var(--ink-faint); }
  .dot { width: 0.55rem; height: 0.55rem; border-radius: 50%; flex: none; }
  .none .dot { opacity: 0.3; }
  .l { flex: 1; }
  .n { font-size: 0.7rem; color: var(--ink-soft); }
  .s { color: var(--ink-faint); }
  .empty { color: var(--ink-faint); font-size: 0.78rem; margin: 0; }
  .warn { color: var(--warn); font-size: 0.78rem; margin: 0; }
  .more { border: 0; padding: 0; margin-top: 0.3rem; font-size: 0.72rem; text-decoration: underline; background: none; }
</style>
