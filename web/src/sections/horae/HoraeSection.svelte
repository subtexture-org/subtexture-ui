<script lang="ts">
  // The horae section: the chosen familiar's render queue. What is rendering
  // now, what waits and in which order horaed will take it, what finished
  // lately with its pictures, and what waits for a prompt horaed cannot
  // write. Talks only to /api/horae. The pictures come from Pan's own
  // thumbnail route, by address, as any page could load them.
  import Edge from '../../shared/Edge.svelte'
  import Familiars from '../../shared/Familiars.svelte'
  import { sides, toggleSides } from '../../shared/sides.svelte'
  import { who } from '../../shared/who.svelte'
  import { readHash, writeHash } from '../../shared/hash'
  import type { SectionProps } from '../../shared/sections'
  import { getHealth, getQueue, getItem, type Queue, type Row, type Health } from './api'
  import { ago, span, when, n } from './format'

  let { active }: SectionProps = $props()

  let queue = $state<Queue | null>(null)
  let queueFor = $state<string | null>(null)
  let error = $state<string | null>(null)
  let health = $state<Health | null>(null)
  let selected = $state<string | null>(readHash('horae')[2] ?? null)
  let item = $state<Record<string, any> | null>(null)
  let itemError = $state<string | null>(null)
  let showCompose = $state(false)
  let now = $state(Date.now())

  const name = $derived(who.id?.split('/')[1] ?? null)
  const held = $derived(who.entries.find((e) => e.id === who.id)?.apps.includes('horae') ?? false)

  async function load(store: string) {
    try {
      const q = await getQueue(store)
      if (who.id !== store) return
      queue = q
      queueFor = store
      error = q.error
    } catch (e) {
      if (who.id === store) error = (e as Error).message
    }
    now = Date.now()
  }

  // An item belongs to one familiar's queue: choosing another closes it.
  let shownFor = who.id
  $effect(() => {
    if (who.id !== shownFor) {
      shownFor = who.id
      selected = null
    }
  })

  // Follow the familiar on screen, and keep its queue current while this
  // section is the one showing.
  $effect(() => {
    const store = who.id
    if (!active || !store) return
    if (queueFor !== store) {
      queue = null
      error = null
    }
    load(store)
    const iv = setInterval(() => load(store), 5000)
    return () => clearInterval(iv)
  })

  $effect(() => {
    if (!active) return
    const poll = async () => {
      try {
        health = await getHealth()
      } catch (e) {
        health = { horaed: null, url: '', error: (e as Error).message }
      }
    }
    poll()
    const iv = setInterval(poll, 15000)
    return () => clearInterval(iv)
  })

  // The open item: its whole record, asked for once per choice.
  $effect(() => {
    const store = who.id
    const id = selected
    if (active) writeHash('horae', [...(store?.split('/') ?? []), id])
    item = null
    itemError = null
    if (!store || !id) return
    getItem(store, id).then(
      (v) => {
        if (selected === id) item = v
      },
      (e) => {
        if (selected === id) itemError = (e as Error).message
      },
    )
  })

  function pick(id: string) {
    selected = selected === id ? null : id
  }

  function onkey(e: KeyboardEvent) {
    if (!active) return
    const t = e.target as HTMLElement
    if (t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA') return
    if (e.key === 'Escape') selected = null
    if (e.key === 'Tab' && !(e.metaKey || e.ctrlKey || e.altKey)) {
      e.preventDefault()
      toggleSides()
    }
  }

  const label = (r: Row) => r.title || r.prompt || r.id
  const thumb = (id: string) => `/api/pan/thumb/${encodeURIComponent(id)}`
  const h = $derived(health?.horaed)
</script>

<svelte:window onkeydown={onkey} />

<div class="page" class:no-left={!sides.left} class:no-right={!sides.right}>
  <header class="top">
    {#if queue && queueFor === who.id}
      {@const c = queue.counts}
      <span class="stat"><b class:live={c.running > 0}>{c.running}</b> rendering</span>
      <span class="stat"><b>{n(c.waiting)}</b> waiting{#if queue.oldest_wait_secs != null}, oldest {span(queue.oldest_wait_secs)}{/if}</span>
      <span class="stat"><b>{n(queue.done.completed_1h)}</b> done in the last hour · {n(queue.done.completed_24h)} in 24h</span>
      {#if queue.done.failed_24h}<span class="stat warn"><b>{queue.done.failed_24h}</b> failed in 24h</span>{/if}
      {#if c.compose}<span class="stat dim">{n(c.compose)} need a prompt</span>{/if}
    {:else if who.id && !held}
      <span class="stat">{name} has no horae queue</span>
    {:else}
      <span class="stat dim">reading {name ?? 'the'} queue…</span>
    {/if}
    <span class="spacer"></span>
    {#if h}
      <span class="stat dim" title="every familiar's queue, from horaed's /horae/health">
        all queues: {n(h.images?.queued ?? 0)} images · {n(h.clips?.queued ?? 0)} clips waiting
        {#if h.imageServers?.lastAnswer?.ok === false}<span class="warn"> · render server not answering</span>{/if}
      </span>
    {/if}
  </header>

  <Edge side="left" />
  <div class="left slot">
    <nav class="rail">
      <Familiars app="horae" />
      {#if queue && queueFor === who.id}
        {@const c = queue.counts}
        <section>
          <h2>queue</h2>
          <dl>
            <dt>rendering</dt><dd>{c.running}</dd>
            <dt>waiting</dt><dd>{n(c.waiting)}</dd>
            <dt>need a prompt</dt><dd>{n(c.compose)}</dd>
            <dt>completed</dt><dd>{n(c.completed)}</dd>
            <dt>failed</dt><dd class:warn={c.failed > 0}>{n(c.failed)}</dd>
            <dt>cancelled</dt><dd>{n(c.cancelled)}</dd>
          </dl>
        </section>
      {/if}
      <span class="grow"></span>
      <footer>
        {#if health?.error}
          <span class="dot dead"></span> {health.error}
        {:else if h}
          <span class="dot"></span> horaed {h.version} · {health?.url.replace('http://', '')}
        {/if}
      </footer>
    </nav>
  </div>

  <main>
    {#if error && !queue}
      <p class="state warn">{error}</p>
    {:else if who.id && !held}
      <p class="state">{name} has no horae queue.</p>
    {:else if !queue || queueFor !== who.id}
      <p class="state">reading {name}'s queue…</p>
    {:else}
      {#if error}<p class="state warn">{error}</p>{/if}

      <section class="lane">
        <h2>rendering now</h2>
        {#each queue.running as r (r.id)}
          {@render row(r, null)}
        {:else}
          <p class="empty">nothing rendering</p>
        {/each}
      </section>

      <section class="lane">
        <h2>waiting · {n(queue.counts.waiting)}<span class="sub">in the order horaed takes them: lower priority first, then oldest</span></h2>
        {#each queue.waiting as r, i (r.id)}
          {@render row(r, i + 1)}
        {:else}
          <p class="empty">nothing waiting</p>
        {/each}
        {#if queue.counts.waiting > queue.waiting.length}
          <p class="empty">and {n(queue.counts.waiting - queue.waiting.length)} more</p>
        {/if}
      </section>

      <section class="lane">
        <h2>finished lately</h2>
        <div class="done">
          {#each queue.finished as r (r.id)}
            <button class="card" class:on={selected === r.id} class:bad={r.status !== 'completed'} onclick={() => pick(r.id)} title={label(r)}>
              {#if r.images.length}
                <span class="thumbs">
                  {#each r.images.slice(0, 4) as im (im)}<img src={thumb(im)} alt="" loading="lazy" />{/each}
                </span>
              {:else}
                <span class="nothumb">{r.status}</span>
              {/if}
              <span class="cap">{ago(r.updated, now)}{#if r.status !== 'completed'} · {r.status}{/if}</span>
            </button>
          {/each}
        </div>
      </section>

      {#if queue.counts.compose}
        <section class="lane">
          <h2>
            <button class="fold" onclick={() => (showCompose = !showCompose)}>{showCompose ? '▾' : '▸'}</button>
            need a prompt · {n(queue.counts.compose)}<span class="sub">horaed cannot write prompts, so these wait until something composes them</span>
          </h2>
          {#if showCompose}
            {#each queue.compose as r (r.id)}
              {@render row(r, null)}
            {/each}
          {/if}
        </section>
      {/if}
    {/if}
  </main>

  <div class="right slot">
    <aside class="inspector">
      {#if !selected}
        <p class="dim">pick an item to see all of it</p>
      {:else if itemError}
        <p class="warn">{itemError}</p>
      {:else if !item}
        <p class="dim">reading {selected}…</p>
      {:else}
        <h2>{item.title ?? item.id}</h2>
        <dl>
          <dt>status</dt><dd>{item.status}{item.step ? ` · ${item.step}` : ''}</dd>
          <dt>process</dt><dd>{item.process}{item.origin ? ` · ${item.origin}` : ''}</dd>
          <dt>priority</dt><dd>{item.priority}</dd>
          <dt>attempts</dt><dd>{item.attempts}</dd>
          <dt>made</dt><dd>{when(item.createdDate)}</dd>
          <dt>changed</dt><dd>{when(item.updatedDate)}</dd>
          {#if item.claimedBy}<dt>worker</dt><dd>{item.claimedBy}</dd>{/if}
          {#if item.payload?.setId}<dt>set</dt><dd>{item.payload.setId}</dd>{/if}
          {#if item.payload?.requestedBy}<dt>asked by</dt><dd title={item.payload.requestedBy}>{item.payload.requestedBy.split('/').pop()}</dd>{/if}
          <dt>id</dt><dd>{item.id}</dd>
        </dl>
        {#if item.lastError}<p class="warn err">{item.lastError}</p>{/if}
        {@const pics = (item.relatedToId ?? []).map((r: string) => r.replace(/[<>]/g, '')).filter((r: string) => r.startsWith('pan/Image/')).map((r: string) => r.slice(10))}
        {#if pics.length}
          <div class="pics">{#each pics as im (im)}<img src={thumb(im)} alt={im} title={im} />{/each}</div>
        {/if}
        {#if item.payload?.prompt}
          <h3>prompt</h3>
          <p class="prompt tint tint-request">{item.payload.prompt}</p>
        {:else if item.payload?.conversation}
          <h3>conversation</h3>
          <p class="prompt">{item.payload.conversation}</p>
        {/if}
        {#if item.payload?.settings}
          <h3>settings</h3>
          <pre>{JSON.stringify(item.payload.settings, null, 1)}</pre>
        {/if}
      {/if}
    </aside>
  </div>
  <Edge side="right" />
</div>

{#snippet row(r: Row, place: number | null)}
  <button class="row" class:on={selected === r.id} onclick={() => pick(r.id)}>
    <span class="place">{place ?? ''}</span>
    <span class="pri" title="priority: lower runs first">p{r.priority}</span>
    <span class="what tint tint-request">{label(r)}</span>
    <span class="meta">
      {r.process}{r.count ? ` ×${r.count}` : ''}{r.status === 'running' && r.claimed_by ? ` · ${r.claimed_by}` : ''}{r.step === 'deliver' ? ' · delivering' : ''}{r.attempts ? ` · try ${r.attempts + 1}` : ''}
    </span>
    <span class="age" title={when(r.created)}>{ago(r.created, now)}</span>
  </button>
{/snippet}

<style>
  .page {
    --left: var(--left-w);
    --right: 28rem;
    display: grid;
    grid-template-columns: var(--edge-w) var(--left) 1fr var(--right) var(--edge-w);
    grid-template-rows: auto 1fr;
    height: 100%;
  }
  .page.no-left { --left: 0px; }
  .page.no-right { --right: 0px; }
  .top {
    grid-column: 1 / -1;
    display: flex;
    align-items: baseline;
    gap: 1.1rem;
    padding: 0.45rem 0.9rem;
    border-bottom: 1px solid var(--rule-strong);
    white-space: nowrap;
    overflow: hidden;
    font-family: var(--mono);
    font-size: 0.75rem;
    color: var(--ink-soft);
  }
  .top b { color: var(--ink); font-weight: 600; }
  .top b.live { color: var(--live); }
  .spacer { flex: 1; }
  .left { grid-column: 2; grid-row: 2; }
  main { grid-column: 3; grid-row: 2; min-width: 0; min-height: 0; overflow-y: auto; padding: 0.4rem 0 3rem; }
  .right { grid-column: 4; grid-row: 2; }

  .rail { display: flex; flex-direction: column; border-right: 1px solid var(--rule); min-height: 0; height: 100%; }
  .rail section { padding: 0.8rem 0.75rem; border-bottom: 1px solid var(--rule); }
  .grow { flex: 1; }
  .rail footer { padding: 0.6rem 0.75rem; border-top: 1px solid var(--rule); font-family: var(--mono); font-size: 0.68rem; color: var(--ink-soft); }
  .dot { display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: var(--live); margin-right: 0.3rem; }
  .dot.dead { background: var(--dead); }

  h2 {
    font-family: var(--mono);
    font-size: 0.72rem;
    font-weight: 400;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--ink-soft);
    margin: 0 0 0.5rem;
  }
  h2 .sub { text-transform: none; letter-spacing: 0; color: var(--ink-faint); margin-left: 0.8rem; }
  h3 { font-family: var(--mono); font-size: 0.68rem; font-weight: 400; letter-spacing: 0.1em; text-transform: uppercase; color: var(--ink-faint); margin: 1.1rem 0 0.35rem; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 0.15rem 0.8rem; margin: 0; font-family: var(--mono); font-size: 0.72rem; }
  dt { color: var(--ink-faint); }
  dd { margin: 0; text-align: right; color: var(--ink); overflow-wrap: anywhere; }
  .inspector dd { text-align: left; }

  .lane { padding: 0.8rem 1.1rem 0.6rem; border-bottom: 1px solid var(--rule); }
  .empty, .state { color: var(--ink-faint); font-size: 0.8rem; margin: 0.2rem 0; }
  .state { padding: 2rem 1.1rem; }
  .row {
    display: grid;
    grid-template-columns: 2.4rem 2.2rem 1fr auto 3rem;
    gap: 0.7rem;
    align-items: baseline;
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    border-bottom: 1px solid var(--rule);
    padding: 0.32rem 0.3rem;
    font: inherit;
    color: var(--ink);
    cursor: pointer;
  }
  .row:hover { background: var(--paper-tint); }
  .row.on, .card.on { background: var(--sel); color: var(--sel-ink); }
  .place, .pri, .meta, .age { font-family: var(--mono); font-size: 0.7rem; color: var(--ink-faint); }
  .place { text-align: right; }
  .age { text-align: right; }
  .what { font-size: 0.8rem; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .fold { background: none; border: 0; color: var(--ink-soft); padding: 0 0.3rem 0 0; font: inherit; cursor: pointer; }

  .done { display: grid; grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr)); gap: 0.5rem; }
  .card {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    padding: 0.3rem;
    background: var(--stage-cell);
    border: 1px solid var(--rule);
    color: var(--ink-soft);
    cursor: pointer;
    font: inherit;
  }
  .card.bad { border-color: color-mix(in oklab, var(--dead), transparent 50%); }
  .thumbs { display: grid; grid-template-columns: repeat(2, 1fr); gap: 2px; aspect-ratio: 1; overflow: hidden; background: var(--stage); }
  .thumbs img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .thumbs img:only-child { grid-column: 1 / -1; grid-row: 1 / 3; }
  .nothumb { aspect-ratio: 1; display: grid; place-items: center; font-family: var(--mono); font-size: 0.7rem; color: var(--ink-faint); background: var(--stage); }
  .cap { font-family: var(--mono); font-size: 0.66rem; text-align: left; }

  .inspector { border-left: 1px solid var(--rule); overflow-y: auto; min-height: 0; height: 100%; padding: 0.8rem 0.9rem 2rem; box-sizing: border-box; }
  .inspector h2 { text-transform: none; letter-spacing: 0; font-family: var(--display); font-size: 0.95rem; color: var(--ink); }
  .prompt { white-space: pre-wrap; font-size: 0.8rem; line-height: 1.45; margin: 0; }
  pre { font-family: var(--mono); font-size: 0.68rem; color: var(--ink-soft); white-space: pre-wrap; margin: 0; }
  .pics { display: grid; grid-template-columns: repeat(2, 1fr); gap: 4px; margin-top: 0.9rem; }
  .pics img { width: 100%; display: block; background: var(--stage); }
  .err { font-family: var(--mono); font-size: 0.72rem; white-space: pre-wrap; }
  .warn { color: var(--warn); }
  .dim { color: var(--ink-faint); }
</style>
