<script lang="ts">
  // The right-hand panel for a video: where it sits in Pan. Its file, the
  // video sets holding it, and the still it was made from, which opens in
  // All photos. Then every fact pand holds about it.
  import type { Facts, Video, VideoSet } from './api'
  import { getFacts, thumbUrl } from './api'
  import { when, count, length, localName, prefixOf, namespaceOf } from './format'
  import Section from './Section.svelte'
  import Copy from './Copy.svelte'

  interface Props {
    video: Video | null
    sets: VideoSet[]
    vset: string | null
    onvset: (set: string | null) => void
    onstill: (id: string) => void
  }
  let { video, sets, vset, onvset, onstill }: Props = $props()

  let facts = $state<Facts | null>(null)
  let error = $state<string | null>(null)
  $effect(() => {
    const want = video?.id
    facts = null
    error = null
    if (!want) return
    const t = setTimeout(() => {
      getFacts(want).then(
        (f) => video?.id === want && (facts = f),
        (e) => video?.id === want && (error = (e as Error).message),
      )
    }, 120)
    return () => clearTimeout(t)
  })

  function pick(...names: string[]): string | null {
    if (!facts) return null
    for (const n of names) for (const [k, v] of Object.entries(facts.facts)) if (localName(k) === n && v[0]) return v[0]
    return null
  }
  const setsHere = $derived(video ? sets.filter((s) => video.sets.includes(s.id)) : [])
  const all = $derived(
    facts
      ? Object.entries(facts.facts)
          .map(([k, v]) => ({ k, name: localName(k), label: prefixOf(k), ns: namespaceOf(k), v }))
          .sort((a, b) => a.label.localeCompare(b.label) || a.name.localeCompare(b.name))
      : [],
  )
  // As for images: the prompt the renderer got, what was asked for, and a
  // handwritten description, in that order.
  const texts = $derived(
    (
      [
        ['renderPrompt', 'render prompt'],
        ['renderRequestInformation', 'render request'],
        ['shortCaption', 'short caption'],
        ['longCaption', 'long caption'],
        ['description', 'description'],
      ] as const
    )
      .map(([k, label]) => ({ k, label, v: pick(k) }))
      .filter((t) => t.v) as { k: string; label: string; v: string }[],
  )
  let opened = $state<Record<string, boolean>>({})
</script>

<aside class="tint tint-video">
  {#if video}
    <header class="head">
      <div class="idline"><code class="id">{video.id}</code><Copy text={video.id} type="Video" /></div>
      <p class="marks">
        <span class="stars">{video.rating ? '★'.repeat(video.rating) : 'no stars'}</span>
        ·
        <span>{video.flag > 0 ? 'picked' : video.flag < 0 ? 'rejected' : 'no flag'}</span>
      </p>
      <p class="date tint tint-date">{when(video.t)}{#if video.duration != null}<span class="len"> · {length(video.duration)}</span>{/if}</p>
    </header>

    {#if error}
      <p class="warn pad">{error}</p>
    {:else if facts}
      {#each texts as t (t.k)}
        <Section key={`vtext-${t.k}`} title={t.label}>
          <p class="text" class:clamped={!opened[t.k] && t.v.length > 400} class:scroll={opened[t.k] && t.v.length > 400}>{t.v}</p>
          {#if t.v.length > 400}
            <button class="more" onclick={() => (opened = { ...opened, [t.k]: !opened[t.k] })}>{opened[t.k] ? 'less' : 'more'}</button>
          {/if}
        </Section>
      {/each}
    {/if}

    {#if video.stills.length}
      <Section key="stills" title="made from">
        <div class="stills">
          {#each video.stills as s (s)}
            <button class="still" onclick={() => onstill(s)} title="open {s} in All photos">
              <img src={thumbUrl(s)} alt="" />
              <code>{s}</code>
            </button>
          {/each}
        </div>
      </Section>
    {/if}

    <Section key="vsets" title="video sets" aside={count(setsHere.length)}>
      <ul class="sets">
        <li class="row"><button class:on={vset === null} onclick={() => onvset(null)}>All videos</button></li>
        {#each setsHere as s (s.id)}
          <li class="row">
            <button class:on={vset === s.id} onclick={() => onvset(s.id)} title="{s.id} · {count(s.count)} clips">{s.id}</button>
            <Copy text={s.id} type="VideoSet" />
          </li>
        {/each}
      </ul>
      {#if !setsHere.length}<p class="empty">in no video set</p>{/if}
    </Section>

    <Section key="video" title="file">
      <dl>
        {#if video.duration != null}<dt>length</dt><dd>{video.duration} s</dd>{/if}
        {#if pick('frameRate')}<dt>frames</dt><dd>{pick('frameRate')} per second</dd>{/if}
        {#if video.width && video.height}<dt>size</dt><dd>{video.width} × {video.height}</dd>{/if}
        {#if pick('mediaType')}<dt>type</dt><dd>{pick('mediaType')}</dd>{/if}
        {#if pick('createdDate')}<dt>added</dt><dd>{pick('createdDate')?.slice(0, 10)}</dd>{/if}
        {#if pick('mediaPath')}<dt>path</dt><dd class="path">{pick('mediaPath')}</dd>{/if}
      </dl>
    </Section>

    {#if facts}
      <Section key="vfacts" title="all facts" aside={count(all.length)} closed>
        <dl class="facts">
          {#each all as f (f.k)}
            <dt title={f.k}>{f.label}:{f.name}</dt>
            <dd>{f.v.join(' · ')}</dd>
          {/each}
        </dl>
      </Section>
    {/if}
  {:else}
    <p class="empty pad">no video here</p>
  {/if}
</aside>

<style>
  aside { border-left: 1px solid var(--rule); overflow-y: auto; min-height: 0; display: flex; flex-direction: column; height: 100%; }
  .pad { padding: 0.6rem 0.9rem; margin: 0; }
  .id { font-size: 0.8rem; }
  .marks { margin: 0.15rem 0 0; font-size: 0.8rem; color: var(--ink-soft); }
  .stars { color: #d9b44a; }
  .date { margin: 0.15rem 0 0; font-family: var(--display); font-size: 1.05rem; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 0.1rem 0.8rem; margin: 0.5rem 0 0; font-size: 0.78rem; }
  dt { color: var(--ink-faint); }
  dd { margin: 0; overflow-wrap: anywhere; }
  .facts { font-size: 0.7rem; }
  .path { font-size: 0.7rem; }
  .text { margin: 0; font-size: 0.8rem; line-height: 1.45; white-space: pre-wrap; overflow-wrap: anywhere; }
  .clamped { max-height: 9rem; overflow: hidden; mask-image: linear-gradient(#000 70%, transparent); }
  /* An opened long text (a render prompt can run to several KB) scrolls in its own box, so the panel below stays in reach. */
  .scroll { max-height: 24rem; overflow-y: auto; }
  .more { border: 0; padding: 0; font-size: 0.72rem; text-decoration: underline; background: none; }
  .sets { list-style: none; margin: 0; padding: 0; }
  .head { padding: 0.6rem 0.9rem; border-bottom: 1px solid var(--rule); }
  .idline { display: flex; gap: 0.5rem; align-items: center; }
  .sets .row { display: flex; align-items: center; gap: 0.3rem; }
  .sets .row button { flex: 1; }
  .sets button { display: flex; flex-direction: column; align-items: flex-start; width: 100%; text-align: left; border: 0; padding: 0.25rem 0.4rem; background: none; font-size: 0.78rem; }
  .sets button:hover { background: var(--paper-tint); color: var(--ink); }
  .sets button.on { background: var(--sel); color: var(--sel-ink); }
  .stills { display: flex; flex-wrap: wrap; gap: 0.5rem; }
  .still { border: 0; padding: 0; background: none; display: flex; flex-direction: column; align-items: flex-start; gap: 0.2rem; }
  .still img { width: 96px; height: 96px; object-fit: contain; background: var(--stage-cell); display: block; }
  .still code { font-size: 0.68rem; }
  .still:hover img { outline: 2px solid var(--ink); }
  .empty { color: var(--ink-faint); font-size: 0.78rem; margin: 0.3rem 0 0; }
  .warn { color: var(--warn); font-size: 0.8rem; }
</style>
