<script lang="ts">
  // What was asked for and what was seen, side by side over the image
  // (goodlux, 2026-11-17): the render request on the left, the caption
  // model's account on the right, whole, so the two can be compared against
  // the picture without scrolling a panel. The letters are sized so both
  // fit the stage; only a very long text scrolls.
  import type { Facts } from './api'
  import { factsOf } from './api'
  import { localName } from './format'

  interface Props {
    id: string | null
    /** 0.15 to 1: how strongly the text sits over the image. */
    opacity: number
  }
  let { id, opacity }: Props = $props()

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

  const asked = $derived(pick('renderRequestInformation', 'renderPrompt', 'description'))
  const short = $derived(pick('shortCaption'))
  const long = $derived(pick('longCaption'))
  const askedParts = $derived(asked ? parts(asked) : [])
  const seenParts = $derived(long ? parts(long) : [])

  // Letter size from the room there is: a column's area over the longer
  // text's length, kept between small-but-readable and comfortably large.
  let w = $state(0)
  let h = $state(0)
  const fs = $derived.by(() => {
    const chars = Math.max(asked?.length ?? 0, (long?.length ?? 0) + (short?.length ?? 0), 200)
    const area = Math.max(0, w / 2 - 40) * Math.max(0, h - 70)
    // A monospace letter takes about 0.6 × 1.5 of its size squared; the
    // rest allows for short lines and the gaps between paragraphs.
    return Math.max(10.5, Math.min(19, Math.sqrt(area / (chars * 0.9 * 1.35))))
  })
</script>

<div class="text" bind:clientWidth={w} bind:clientHeight={h} style="--o: {opacity}; font-size: {fs}px">
  {#if error}
    <p class="note">could not read this image's texts: {error}</p>
  {:else if facts}
    <section>
      <h5>asked for</h5>
      {#each askedParts as p, i (i)}<p>{#if p.head}<b>{p.head}</b>{' '}{/if}{p.body}</p>{:else}<p class="note">no render request on this image</p>{/each}
    </section>
    <section>
      <h5>seen</h5>
      {#if short}<p class="lead">{short}</p>{/if}
      {#each seenParts as p, i (i)}<p>{#if p.head}<b>{p.head}</b>{' '}{/if}{p.body}</p>{/each}
      {#if !short && !long}<p class="note">no caption on this image yet</p>{/if}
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
  .note { opacity: 0.7; }
</style>
