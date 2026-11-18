<script lang="ts">
  // The render request and the caption, side by side over the image
  // (goodlux, 2026-11-17): the request on the left, the caption on the
  // right, each under the name it already has, whole, so the two can be compared against
  // the picture without scrolling a panel. The letters are sized so both
  // fit the stage; only a very long text scrolls.
  import type { Facts, Regions } from './api'
  import { factsOf, labelHue } from './api'
  import { localName } from './format'
  import type { Word } from './pos'
  import { tag, tagged } from './pos'

  interface Props {
    id: string | null
    /** 0.15 to 1: how strongly the text sits over the image. */
    opacity: number
    /** Nouns, verbs and adjectives each in their own colour. */
    colour: boolean
    /** SAM 3's regions, when its overlay is on: a word SAM 3 was asked to
     *  find then takes its outline's colour, and pointing at the word
     *  lights the outline (Selkie's idea, 2026-11-17). */
    regions?: Regions | null
    segOnly?: string | null
    onseghover?: (label: string | null) => void
    onsegsolo?: (label: string | null) => void
    /** Room left clear at the foot, in pixels: a clip's own controls sit there. */
    foot?: number
  }
  let { id, opacity, colour, regions = null, segOnly = null, onseghover, onsegsolo, foot = 0 }: Props = $props()

  let facts = $state<Facts | null>(null)
  let error = $state<string | null>(null)
  $effect(() => {
    const want = id
    facts = null
    error = null
    if (!want) return
    // Asked for once the cursor rests, as the panel does.
    const t = setTimeout(() => {
      factsOf(want).then(
        (f) => id === want && (facts = f),
        (e) => id === want && (error = (e as Error).message),
      )
    }, 140)
    return () => clearTimeout(t)
  })

  function pick(...names: string[]): string | null {
    if (!facts) return null
    for (const n of names)
      for (const [k, v] of Object.entries(facts.facts)) if (localName(k) === n && v.length && v[0].trim()) return v[0].trim()
    return null
  }
  /** A request written as "SUBJECT: … MOOD: …" reads better with each part
   *  on its own line; any other text is left as its own paragraphs. */
  function parts(s: string): { head: string | null; body: string }[] {
    const out: { head: string | null; body: string }[] = []
    for (const para of s.split(/\n\s*\n/)) {
      const bits = para.split(/(?:^|\s)([A-Z][A-Z ]{2,24}):\s/)
      if (bits[0].trim()) out.push({ head: null, body: bits[0].trim() })
      for (let i = 1; i < bits.length; i += 2) out.push({ head: bits[i], body: (bits[i + 1] ?? '').trim() })
    }
    return out
  }

  // The left column is headed by the name its text already has.
  const request = $derived(pick('renderRequestInformation'))
  const prompt = $derived(pick('renderPrompt'))
  const asked = $derived(request ?? prompt)
  const askedName = $derived(request || !prompt ? 'render request' : 'render prompt')
  // The right column is the caption where there is one. A clip has none
  // yet, so it shows Pan's description of the clip under that name
  // (goodlux, 2026-11-17).
  const described = $derived(pick('description'))
  const short = $derived(pick('shortCaption'))
  const long = $derived(pick('longCaption'))
  const askedParts = $derived(asked ? parts(asked) : [])
  const hasCaption = $derived(!!(short || long))
  const seenParts = $derived(long ? parts(long) : !short && described ? parts(described) : [])

  // Each paragraph's words by kind, filled in as the tagger answers; until
  // then, and with colours off, the paragraph is drawn plain.
  let words = $state<Record<string, Word[]>>({})
  $effect(() => {
    if (!colour && !regions) return
    for (const p of [...askedParts, ...seenParts, ...(short ? [{ body: short }] : [])]) {
      const b = p.body
      if (!b || words[b]) continue
      const hit = tagged(b)
      if (hit) words[b] = hit
      else tag(b).then((w) => (words[b] = w), () => {})
    }
  })

  // SAM 3's nouns by their bare form, each with whether it found any.
  const bare = (s: string) => s.toLowerCase().replace(/[^a-z ]/g, '').trim()
  const single = (s: string) => s.replace(/(ches|shes|sses|xes)$/, (m) => m.slice(0, -2)).replace(/ies$/, 'y').replace(/([^s])s$/, '$1')
  const nouns = $derived.by(() => {
    const m = new Map<string, { label: string; found: boolean }>()
    if (!regions || regions.id !== id) return m
    const found = new Set(regions.regions.map((r) => r.label))
    for (const l of new Set([...regions.asked, ...found])) m.set(single(bare(l)), { label: l, found: found.has(l) })
    return m
  })
  const longest = $derived(Math.max(1, ...[...nouns.keys()].map((k) => k.split(' ').length)))
  interface Linked extends Word {
    label?: string
    found?: boolean
  }
  /** The words, with each run that names one of SAM 3's nouns marked, the
   *  longest name first ("concrete slab" before "slab"). */
  function linked(ws: Word[]): Linked[] {
    if (!nouns.size) return ws
    const out: Linked[] = ws.map((w) => ({ ...w }))
    for (let i = 0; i < out.length; i++) {
      for (let n = Math.min(longest, out.length - i); n >= 1; n--) {
        const run = out.slice(i, i + n)
        // A run stops at a full stop or comma: "path. Moss" is two things.
        if (run.slice(0, -1).some((w) => /[.,;:!?]/.test(w.post))) continue
        const key = run.map((w) => bare(w.text)).join(' ')
        const hit = nouns.get(single(key)) ?? nouns.get(key)
        if (!hit) continue
        for (const w of run) Object.assign(w, hit)
        i += n - 1
        break
      }
    }
    return out
  }

  // Letter size from the room there is: a column's area over the longer
  // text's length, kept between small-but-readable and comfortably large.
  let w = $state(0)
  let h = $state(0)
  // A short text is sized as if it were a typical photo's request and
  // caption, so a clip with a one-line description reads at the same size
  // as a photo and does not grow to fill the room (goodlux, 2026-11-17).
  const TYPICAL = 1600
  const fs = $derived.by(() => {
    const chars = Math.max(asked?.length ?? 0, hasCaption ? (long?.length ?? 0) + (short?.length ?? 0) : (described?.length ?? 0), TYPICAL)
    const area = Math.max(0, w / 2 - 40) * Math.max(0, h - 70)
    // A monospace letter takes about 0.6 × 1.5 of its size squared; the
    // rest allows for short lines and the gaps between paragraphs.
    return Math.max(10.5, Math.min(19, Math.sqrt(area / (chars * 0.9 * 1.35))))
  })
</script>

{#snippet body(text: string)}
  {@const ws = colour || regions ? words[text] : undefined}
  {#if ws && regions}
    {#each linked(ws) as w, i (i)}{w.pre}{#if w.label && w.found}<span
          class="seg"
          class:only={segOnly === w.label}
          style="--c: hsl({labelHue(w.label)} 90% 62%)"
          role="presentation"
          title="SAM 3 found “{w.label}”: click to show it alone"
          onpointerenter={() => onseghover?.(w.label!)}
          onpointerleave={() => onseghover?.(null)}
          onclick={() => onsegsolo?.(segOnly === w.label ? null : w.label!)}>{w.text}</span>{:else if w.label}<span class="unfound" title="SAM 3 was asked for “{w.label}” and found none">{w.text}</span>{:else}{w.text}{/if}{w.post}{/each}
  {:else if ws}{#each ws as w, i (i)}{w.pre}<span class={w.kind}>{w.text}</span>{w.post}{/each}{:else}{text}{/if}
{/snippet}

<div class="text" bind:clientWidth={w} bind:clientHeight={h} style="--o: {opacity}; font-size: {fs}px; bottom: {12 + foot}px">
  {#if error}
    <p class="note">could not read this image's texts: {error}</p>
  {:else if facts}
    <section>
      <h5>{askedName}</h5>
      {#each askedParts as p, i (i)}<p>{#if p.head}<b>{p.head}</b>{' '}{/if}{@render body(p.body)}</p>{:else}<p class="note">no render request or render prompt here</p>{/each}
    </section>
    <section>
      <h5>{hasCaption || !described ? 'caption' : 'description'}</h5>
      {#if short}<p class="lead">{@render body(short)}</p>{/if}
      {#each seenParts as p, i (i)}<p>{#if p.head}<b>{p.head}</b>{' '}{/if}{@render body(p.body)}</p>{/each}
      {#if !hasCaption && !described}<p class="note">no caption here yet</p>{/if}
    </section>
  {/if}
</div>

<style>
  .text {
    position: absolute;
    inset: 12px;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 28px;
    padding: 10px 14px;
    color: #4dff88;
    opacity: var(--o);
    font-family: var(--mono);
    line-height: 1.5;
    text-shadow: 0 0 7px rgba(60, 255, 130, 0.7), 0 0 2px #000, 0 0 2px #000, 0 0 5px #000;
    /* The image under it still takes the double click and the pointer. */
    pointer-events: none;
    z-index: 3;
  }
  section { min-height: 0; overflow-y: auto; pointer-events: auto; scrollbar-width: none; }
  h5 { margin: 0 0 0.5em; font-size: 0.72em; font-weight: normal; letter-spacing: 0.18em; text-transform: uppercase; opacity: 0.75; }
  p { margin: 0 0 0.7em; }
  b { font-weight: normal; letter-spacing: 0.08em; color: #c8ffd9; }
  .lead { color: #c8ffd9; }
  /* A word SAM 3 found wears its outline's colour; one it was asked for
     and did not find is only underlined, dotted. */
  .seg { color: var(--c); text-shadow: 0 0 7px var(--c), 0 0 2px #000, 0 0 5px #000; border-bottom: 1px solid var(--c); cursor: pointer; }
  .seg:hover, .seg.only { background: var(--c); color: #000; text-shadow: none; }
  .unfound { border-bottom: 1px dotted currentColor; }
  /* Things gold, doings rose, qualities blue; the small words stay green. */
  .n { color: #ffd84a; text-shadow: 0 0 7px rgba(255, 210, 60, 0.7), 0 0 2px #000, 0 0 5px #000; }
  .v { color: #ff7aa8; text-shadow: 0 0 7px rgba(255, 100, 150, 0.7), 0 0 2px #000, 0 0 5px #000; }
  .a { color: #6fd0ff; text-shadow: 0 0 7px rgba(90, 190, 255, 0.7), 0 0 2px #000, 0 0 5px #000; }
  .note { opacity: 0.7; }
</style>
