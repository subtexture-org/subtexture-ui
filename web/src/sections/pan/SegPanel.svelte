<script lang="ts">
  // SAM 3 in the right panel: each noun it was asked to find and how many
  // of it were found, so a miss is as visible as a hit. Pointing at a noun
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
    ontoggle: () => void
    onhover: (label: string | null) => void
    onsolo: (label: string | null) => void
  }
  let { on, regions, loading, error, only, ontoggle, onhover, onsolo }: Props = $props()

  interface Noun { label: string; n: number; best: number | null; asked: boolean }
  const nouns = $derived.by<Noun[]>(() => {
    if (!regions) return []
    const by = new Map<string, Noun>()
    for (const a of regions.asked) by.set(a, { label: a, n: 0, best: null, asked: true })
    for (const r of regions.regions) {
      const x = by.get(r.label) ?? { label: r.label, n: 0, best: null, asked: false }
      x.n++
      if (r.score != null && (x.best == null || r.score > x.best)) x.best = r.score
      by.set(r.label, x)
    }
    // Found first, most first; then what was asked for and not found.
    return [...by.values()].sort((a, b) => b.n - a.n || a.label.localeCompare(b.label))
  })
</script>

<Section key="sam3" title="SAM 3" aside={regions?.segmented ? `${regions.regions.length} regions` : null}>
  <button class="toggle" class:active={on} onclick={ontoggle} title="draw SAM 3's regions on the full-size image (S)">
    {on ? 'overlay on' : 'overlay off'} <kbd>S</kbd>
  </button>
  {#if !on}
    <p class="empty">Press S to see what SAM 3 found.</p>
  {:else if error}
    <p class="warn">{error}</p>
  {:else if !regions}
    <p class="empty">{loading ? 'asking pand…' : ''}</p>
  {:else if !regions.segmented}
    <p class="empty">SAM 3 has not looked at this image yet.</p>
  {:else}
    <p class="meta">
      {regions.model ?? 'segment'}{#if regions.min_confidence != null} · kept at {regions.min_confidence} or more{/if}{#if regions.produced}
        · {regions.produced.slice(0, 10)}{/if}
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
            title={x.n ? (only === x.label ? 'show every noun again' : `show only ${x.label}`) : 'asked for, not found'}
          >
            <span class="dot" style="background: hsl({labelHue(x.label)} 90% 62%)"></span>
            <span class="l">{x.label}</span>
            <span class="n">{x.n ? x.n : 'not found'}{#if x.best != null}<span class="s">&nbsp;· best {x.best.toFixed(2)}</span>{/if}</span>
          </button>
        </li>
      {/each}
    </ul>
    {#if only}<button class="more" onclick={() => onsolo(null)}>show every noun</button>{/if}
  {/if}
</Section>

<style>
  .toggle { font-size: 0.72rem; padding: 0.15rem 0.45rem; margin-bottom: 0.4rem; }
  .toggle.active { background: var(--sel); color: var(--sel-ink); }
  kbd { font-family: var(--mono); font-size: 0.62rem; border: 1px solid var(--rule-strong); padding: 0 0.2rem; }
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
