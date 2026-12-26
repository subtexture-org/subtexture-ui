<script lang="ts">
  // The right-hand panel: what Pan knows about the image under the cursor,
  // in sections that fold. Facts are asked for only once the cursor has
  // rested for a moment, so holding an arrow key down does not send a
  // request per image.
  //
  // Pan stores anything, so most of this must make sense for a store of
  // screenshots as much as for generated images. File, rating, sets and all
  // facts are there for every image. Description and Generation appear only
  // when the image has facts of that kind.
  import type { Facts, Images, SetInfo, Video } from './api'
  import { factsOf, getSetsOf, thumbUrl } from './api'
  import { when, count, length, localName, namespaceOf, prefixOf } from './format'
  import Section from './Section.svelte'
  import Copy from './Copy.svelte'
  import type { Snippet } from 'svelte'

  interface Props {
    store: string | null
    images: Images | null
    cursor: number
    set: string | null
    onset: (set: string | null) => void
    /** The clips made from this image: a clip's "made from", read the
     *  other way round (per goodlux). */
    clips?: Video[]
    onclip?: (id: string) => void
    /** Drawn after the texts: the SAM 3 section. */
    extra?: Snippet
  }
  let { store, images, cursor, set, onset, clips = [], onclip, extra }: Props = $props()

  const id = $derived(images && cursor >= 0 && cursor < images.ids.length ? images.ids[cursor] : null)
  let facts = $state<Facts | null>(null)
  let sets = $state<SetInfo[] | null>(null)
  let error = $state<string | null>(null)
  const cache = new Map<string, { facts: Facts; sets: SetInfo[] | null }>()

  $effect(() => {
    const want = id
    const st = store
    error = null
    if (!want || !st) {
      facts = null
      sets = null
      return
    }
    const key = `${st}/${want}`
    const hit = cache.get(key)
    if (hit) {
      facts = hit.facts
      sets = hit.sets
      return
    }
    facts = null
    sets = null
    const t = setTimeout(() => {
      Promise.all([factsOf(want), getSetsOf(st, want).then((r) => r.sets, () => null)]).then(
        ([f, s]) => {
          if (cache.size > 500) cache.clear()
          cache.set(key, { facts: f, sets: s })
          if (id === want) {
            facts = f
            sets = s
          }
        },
        (e) => {
          if (id === want) error = (e as Error).message
        },
      )
    }, 140)
    return () => clearTimeout(t)
  })

  /** The first value of the first of these local names that is present. */
  function pickFact(f: Facts | null, ...names: string[]): string | null {
    if (!f) return null
    for (const n of names) {
      for (const [k, v] of Object.entries(f.facts)) if (localName(k) === n && v.length && v[0] !== '') return v[0]
    }
    return null
  }


  const size = $derived.by(() => {
    const w = pickFact(facts, 'width')
    const h = pickFact(facts, 'height')
    return w && h ? `${w} × ${h}` : null
  })
  const type = $derived(pickFact(facts, 'mediaType'))
  const path = $derived(pickFact(facts, 'mediaPath', 'sourceFile'))
  const added = $derived(pickFact(facts, 'createdDate'))
  // The texts that say what an image is, most useful first (per goodlux): what Qwen sees
  // (short, then long caption), what was asked
  // for (renderRequestInformation), and the prompt the renderer got. A
  // handwritten pan:description, where one exists, after them.
  const texts = $derived(
    (
      [
        ['shortCaption', 'short caption'],
        ['longCaption', 'long caption'],
        ['renderRequestInformation', 'render request'],
        ['renderPrompt', 'render prompt'],
        ['description', 'description'],
      ] as const
    )
      .map(([k, label]) => ({ k, label, v: pickFact(facts, k) }))
      .filter((t) => t.v) as { k: string; label: string; v: string }[],
  )
  const gen = $derived(
    [
      ['model', pickFact(facts, 'genModel', 'model')],
      ['seed', pickFact(facts, 'seed', 'genSeed')],
      ['steps', pickFact(facts, 'genSteps', 'steps')],
      ['engine', pickFact(facts, 'GenEngine', 'genEngine')],
    ].filter(([, v]) => v) as [string, string][],
  )
  const all = $derived(
    facts
      ? Object.entries(facts.facts)
          .map(([k, v]) => ({ k, name: localName(k), ns: namespaceOf(k), label: prefixOf(k), v }))
          .sort((a, b) => a.label.localeCompare(b.label) || a.ns.localeCompare(b.ns) || a.name.localeCompare(b.name))
      : [],
  )
  // One group per vocabulary, so its name is said once, not on every line.
  // Grouped by the full namespace, so two that share a short name stay apart.
  const groups = $derived.by(() => {
    const out: { ns: string; label: string; rows: typeof all }[] = []
    for (const f of all) {
      if (out.at(-1)?.ns !== f.ns) out.push({ ns: f.ns, label: f.label, rows: [] })
      out.at(-1)!.rows.push(f)
    }
    return out
  })
  // Long texts open per kind of text, and stay open from image to image.
  let opened = $state<Record<string, boolean>>({})
</script>

<aside class="tint tint-photo">
  {#if id && images}
    <header class="head">
      <div class="idline"><code class="id">{id}</code><Copy text={id} type="Image" /></div>
      <p class="date tint tint-date">{when(images.t[cursor])}</p>
      <p class="marks">
        <span class="stars">{images.rating[cursor] ? '★'.repeat(images.rating[cursor]) : 'no stars'}</span>
        ·
        <span>{images.flag[cursor] > 0 ? 'picked' : images.flag[cursor] < 0 ? 'rejected' : 'no flag'}</span>
      </p>
    </header>
    {@render extra?.()}

    {#if error}
      <p class="warn pad">{error}</p>
    {:else if !facts}
      <p class="empty pad">…</p>
    {:else}
      {#each texts as t (t.k)}
        <div class="tint-wrap {t.k.endsWith('Caption') ? 'tint tint-caption' : t.k.startsWith('render') ? 'tint tint-request' : ''}">
        <Section key={`text-${t.k}`} title={t.label}>
          <p class="text" class:clamped={!opened[t.k] && t.v.length > 400} class:scroll={opened[t.k] && t.v.length > 400}>{t.v}</p>
          {#if t.v.length > 400}
            <button class="more" onclick={() => (opened = { ...opened, [t.k]: !opened[t.k] })}>{opened[t.k] ? 'less' : 'more'}</button>
          {/if}
        </Section>
        </div>
      {/each}
      {#if !texts.length}<p class="empty pad">no caption or prompt on this image</p>{/if}
    {/if}

    {#if clips.length}
      <div class="tint tint-wrap tint-video">
      <Section key="clips" title="videos made from this" aside={count(clips.length)}>
        <div class="stills">
          {#each clips as c (c.id)}
            <button class="still" onclick={() => onclip?.(c.id)} title="open clip {c.id} in All videos">
              <img src={thumbUrl(c.id)} alt="" />
              <code>{c.id}{#if c.duration != null}{' · '}{length(c.duration)}{/if}</code>
            </button>
          {/each}
        </div>
      </Section>
      </div>
    {/if}

    <Section key="sets" title="sets" aside={sets ? count(sets.length) : null}>
      {#if sets === null}
        <p class="empty">…</p>
      {:else}
        <ul class="sets">
          <li class="row">
            <button class:on={set === null} onclick={() => onset(null)}>All photos</button>
          </li>
          {#each sets as s (s.id)}
            <li class="row">
              <button class:on={set === s.id} onclick={() => onset(s.id)} title="{s.id} · {count(s.count)}">
                <span class="name">{s.id}</span>
              </button>
              <Copy text={s.id} type="ImageSet" {store} />
            </li>
          {/each}
        </ul>
        {#if !sets.length}<p class="empty">in no set</p>{/if}
      {/if}
    </Section>

    <Section key="file" title="file">
      <dl>
        {#if size}<dt>size</dt><dd>{size}</dd>{/if}
        {#if type}<dt>type</dt><dd>{type}</dd>{/if}
        {#if added}<dt>added</dt><dd>{added.slice(0, 10)}</dd>{/if}
        {#if path}<dt>path</dt><dd class="path">{path}</dd>{/if}
        {#each gen as [k, v] (k)}<dt>{k}</dt><dd>{v}</dd>{/each}
      </dl>
    </Section>

    {#if facts}
      <Section key="facts" title="all facts" aside={count(all.length)} closed>
        {#each groups as g (g.ns)}
          <h3 class="label" title={g.ns}>{g.label || 'other'}</h3>
          <dl class="facts">
            {#each g.rows as f (f.k)}
              <dt title={f.k}>{f.name}</dt>
              <dd>{f.v.join(' · ')}</dd>
            {/each}
          </dl>
        {/each}
      </Section>
    {/if}
  {:else}
    <p class="empty pad">pick a store and a set</p>
  {/if}
</aside>

<style>
  aside {
    border-left: 1px solid var(--rule);
    overflow-y: auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .pad { padding: 0.6rem 0.9rem; margin: 0; }
  .label {
    font-family: var(--mono);
    font-size: 0.68rem;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--ink-faint);
    margin: 0.7rem 0 0.3rem;
  }
  .id { font-size: 0.8rem; }
  .date { margin: 0.15rem 0 0; font-family: var(--display); font-size: 1.05rem; }
  .marks { margin: 0; font-size: 0.8rem; color: var(--ink-soft); }
  .stars { color: #b8901c; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 0.1rem 0.8rem; margin: 0.5rem 0 0; font-size: 0.78rem; }
  dt { color: var(--ink-faint); }
  dd { margin: 0; overflow-wrap: anywhere; }
  .path { font-size: 0.7rem; }
  .text { margin: 0; font-size: 0.8rem; line-height: 1.45; white-space: pre-wrap; overflow-wrap: anywhere; }
  .head { padding: 0.6rem 0.9rem; border-bottom: 1px solid var(--rule); }
  .stills { display: flex; flex-wrap: wrap; gap: 0.5rem; }
  .still { border: 0; padding: 0; background: none; display: flex; flex-direction: column; align-items: flex-start; gap: 0.2rem; }
  .still img { width: 96px; height: 96px; object-fit: contain; background: var(--stage-cell); display: block; }
  .still code { font-size: 0.68rem; }
  .still:hover { background: none; }
  .still:hover img { outline: 2px solid var(--ink); }
  .idline { display: flex; gap: 0.5rem; align-items: center; }
  .sets .row { display: flex; align-items: center; gap: 0.3rem; }
  .sets .row button { flex: 1; }
  .clamped { max-height: 9rem; overflow: hidden; mask-image: linear-gradient(#000 70%, transparent); }
  /* An opened long text (a render prompt can run to several KB) scrolls in its own box, so the panel below stays in reach. */
  .scroll { max-height: 24rem; overflow-y: auto; }
  .more { border: 0; padding: 0; font-size: 0.72rem; text-decoration: underline; background: none; align-self: flex-start; }
  .more:hover { background: none; color: var(--ink); }
  .sets { list-style: none; margin: 0; padding: 0; max-height: 14rem; overflow-y: auto; }
  .sets button {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    border: 0;
    background: none;
    padding: 0.2rem 0.4rem;
    text-align: left;
    font-size: 0.74rem;
  }
  .sets button:hover { background: var(--paper-tint); color: var(--ink); }
  .sets button.on { background: var(--sel); color: var(--sel-ink); }
  .sets .name { overflow-wrap: anywhere; }
  /* Name above value, so a long name never squeezes the value into a sliver. */
  dl.facts { display: block; margin: 0; font-size: 0.72rem; }
  dl.facts dt { color: var(--ink-faint); margin-top: 0.35rem; overflow-wrap: anywhere; }
  dl.facts dd { padding-bottom: 0.3rem; border-bottom: 1px solid var(--rule); white-space: pre-wrap; }
  .empty { color: var(--ink-faint); font-size: 0.8rem; margin: 0; }
  .warn { color: var(--warn); font-size: 0.8rem; }
</style>
