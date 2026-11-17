<script lang="ts">
  // The left rail: the stores pand holds, then the open store's photos and
  // videos, each with its own sets (goodlux, 2026-11-12: two kinds of set
  // because they behave differently), and at the foot what the keys do.
  // Sets are listed by name only and filed into months and days by the date
  // of their first item; one filter box finds a set of either kind
  // (goodlux, 2026-11-13).
  import type { Store, IndexState, Health, Videos } from './api'
  import { hasPhoto, mediaIdIn, callerLine } from './api'
  import { count, day } from './format'
  import Section from './Section.svelte'
  import Keys from './Keys.svelte'

  interface Props {
    stores: Store[]
    current: Store | null
    index: IndexState | null
    set: string | null
    health: Health | null
    onstore: (s: Store) => void
    onset: (set: string | null) => void
    /** Which kind is open, and the open video set. */
    kind: 'photos' | 'videos'
    videos: Videos | null
    videosError: string | null
    vset: string | null
    onvset: (set: string | null) => void
    /** Open one photo or one clip by its id, from the find box. */
    onfindphoto: (id: string) => void
    onfindvideo: (id: string) => void
  }
  let { stores, current, index, set, health, onstore, onset, kind, videos, videosError, vset, onvset, onfindphoto, onfindvideo }: Props = $props()

  /** A set, either kind, as the rail lists it. */
  interface Row { id: string; count: number; first: number }

  let filter = $state('')
  const f = $derived(filter.trim().toLowerCase())

  // The same box finds one photo or clip by its id (goodlux, 2026-11-17).
  // A bare id, a Pan address or a file name all work. Clips are already
  // here; whether a photo exists is asked of pand, through its facts.
  const wantId = $derived(mediaIdIn(filter))
  let hit = $state<{ id: string; kind: 'photo' | 'video' } | null>(null)
  let missing = $state<string | null>(null)
  $effect(() => {
    const id = wantId
    const st = current?.id
    hit = null
    missing = null
    if (!id || !st) return
    if (videos?.videos.some((x) => x.id === id)) {
      hit = { id, kind: 'video' }
      return
    }
    const t = setTimeout(() => {
      hasPhoto(st, id).then(
        (p) => {
          if (wantId !== id) return
          if (p) hit = { id, kind: 'photo' }
          else missing = id
        },
        () => {},
      )
    }, 150)
    return () => clearTimeout(t)
  })
  function openHit() {
    if (!hit) return
    const h = hit
    filter = ''
    if (h.kind === 'video') onfindvideo(h.id)
    else onfindphoto(h.id)
  }
  function onFindKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && hit) {
      e.preventDefault()
      openHit()
      ;(e.currentTarget as HTMLInputElement).blur()
    } else if (e.key === 'Escape') {
      filter = ''
      ;(e.currentTarget as HTMLInputElement).blur()
    }
  }
  const photoSets = $derived<Row[]>((index?.sets ?? []).filter((s) => !f || s.id.toLowerCase().includes(f)))
  const videoSets = $derived<Row[]>((videos?.sets ?? []).filter((s) => !f || s.id.toLowerCase().includes(f)))
  // 2,000 sets are 2,000 buttons; fine to draw, but a long filtered list is
  // drawn in pieces so typing never stalls on it.
  let shown = $state(300)
  $effect(() => {
    void filter
    void index
    shown = 300
  })

  // Months, then days, newest first. The sets already come newest first, so
  // grouping is one pass.
  interface Day { key: string; title: string; sets: Row[] }
  interface Month { key: string; title: string; days: Day[]; n: number }
  const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
  function treeOf(sets: Row[]): Month[] {
    const out: Month[] = []
    for (const s of sets) {
      const d = new Date(s.first * 1000)
      const mk = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}`
      const dk = day(s.first)
      let m = out.at(-1)
      if (m?.key !== mk) out.push((m = { key: mk, title: `${MONTHS[d.getMonth()]} ${d.getFullYear()}`, days: [], n: 0 }))
      let dd = m.days.at(-1)
      if (dd?.key !== dk) m.days.push((dd = { key: dk, title: `${d.getDate()} ${MONTHS[d.getMonth()]}`, sets: [] }))
      dd.sets.push(s)
      m.n++
    }
    return out
  }
  const photoTree = $derived(treeOf(index?.sets ?? []))
  const videoTree = $derived(treeOf(videos?.sets ?? []))

  // Which months and days are open, per kind. Unless you have said
  // otherwise, the newest month and day are open, and so are the ones
  // holding the open set.
  let opened = $state<Record<string, boolean>>(readOpened())
  function readOpened(): Record<string, boolean> {
    try {
      return JSON.parse(localStorage.getItem('pan.setdays') ?? '{}') ?? {}
    } catch {
      return {}
    }
  }
  const openDay = $derived.by(() => {
    const s = kind === 'videos' ? videos?.sets.find((x) => x.id === vset) : index?.sets?.find((x) => x.id === set)
    return s ? `${kind}:${day(s.first)}` : null
  })
  function isOpen(key: string, newest: boolean): boolean {
    return opened[key] ?? (newest || (!!openDay && openDay.startsWith(key)))
  }
  function toggle(key: string, newest: boolean) {
    opened = { ...opened, [key]: !isOpen(key, newest) }
    try {
      localStorage.setItem('pan.setdays', JSON.stringify(opened))
    } catch {}
  }
</script>

{#snippet setButton(s: Row, which: 'photos' | 'videos')}
  {@const on = kind === which && (which === 'videos' ? vset : set) === s.id}
  <li>
    <button class="set" class:on onclick={() => (which === 'videos' ? onvset(s.id) : onset(s.id))} title="{s.id} · {count(s.count)}">
      <span class="name">{s.id}</span>
    </button>
  </li>
{/snippet}

{#snippet tree(months: Month[], which: 'photos' | 'videos')}
  {#each months as m, mi (m.key)}
    {@const mk = `${which}:${m.key}`}
    {@const mOpen = isOpen(mk, mi === 0)}
    <li>
      <button class="fold month tint tint-date" onclick={() => toggle(mk, mi === 0)} aria-expanded={mOpen}>
        <span class="tri">{mOpen ? '▾' : '▸'}</span><span class="t">{m.title}</span><span class="c">{count(m.n)}</span>
      </button>
    </li>
    {#if mOpen}
      {#each m.days as d, di (d.key)}
        {@const dk = `${which}:${d.key}`}
        {@const dOpen = isOpen(dk, mi === 0 && di === 0)}
        <li>
          <button class="fold dayrow tint tint-date" onclick={() => toggle(dk, mi === 0 && di === 0)} aria-expanded={dOpen}>
            <span class="tri">{dOpen ? '▾' : '▸'}</span><span class="t">{d.title}</span><span class="c">{count(d.sets.length)}</span>
          </button>
        </li>
        {#if dOpen}
          {#each d.sets as s (s.id)}{@render setButton(s, which)}{/each}
        {/if}
      {/each}
    {/if}
  {/each}
{/snippet}

<nav>
  <Section key="stores" title="stores" aside={count(stores.length)}>
    <ul class="stores">
      {#each stores as s (s.id)}
        <li>
          <button class:on={current?.id === s.id} disabled={!s.images} onclick={() => onstore(s)}>
            <span class="name">{s.name}</span>
            <span class="n">{count(s.images)}</span>
          </button>
        </li>
      {/each}
    </ul>
  </Section>

  {#if current}
    <div class="find">
      <input type="search" placeholder="find a set, photo or clip by id" bind:value={filter} onkeydown={onFindKey} />
      {#if hit}
        <button class="hit" onclick={openHit} title="open it (Enter)">
          open {hit.kind === 'video' ? 'clip' : 'photo'} <code>{hit.id}</code> <span class="k">↵</span>
        </button>
      {:else if missing && filter.trim() === missing}
        <p class="empty nohit">no photo or clip {missing} in {current.name}</p>
      {/if}
    </div>

    <div class="tint tint-wrap tint-photo">
    <Section key="sets" title="photos" aside={index?.sets ? `${count(photoSets.length)} sets` : null} grow>
      {#if index?.ready}
        <ul class="setlist" class:tree={!f}>
          {#if !f}
            <li>
              <button class:on={kind === 'photos' && set === null} onclick={() => onset(null)}>
                <span class="name all">All photos</span><span class="n">{count(index.count)}</span>
              </button>
            </li>
            {@render tree(photoTree, 'photos')}
          {:else}
            {#each photoSets.slice(0, shown) as s (s.id)}{@render setButton(s, 'photos')}{/each}
            {#if photoSets.length > shown}
              <li><button class="more" onclick={() => (shown += 500)}>{count(photoSets.length - shown)} more</button></li>
            {/if}
            {#if !photoSets.length}<li class="empty">no photo set matches</li>{/if}
          {/if}
        </ul>
      {:else if index?.error}
        <p class="warn">{index.error}</p>
      {:else}
        <p class="empty">reading {current.name}'s store from pand…</p>
      {/if}
    </Section>
    </div>

    <div class="tint tint-wrap tint-video">
    <Section key="videos" title="videos" aside={videos ? `${count(videoSets.length)} sets` : null} grow>
      {#if videos}
        <ul class="setlist" class:tree={!f}>
          {#if !f}
            <li>
              <button class:on={kind === 'videos' && vset === null} onclick={() => onvset(null)}>
                <span class="name all">All videos</span><span class="n">{count(videos.videos.length)}</span>
              </button>
            </li>
            {@render tree(videoTree, 'videos')}
          {:else}
            {#each videoSets as s (s.id)}{@render setButton(s, 'videos')}{/each}
            {#if !videoSets.length}<li class="empty">no video set matches</li>{/if}
          {/if}
        </ul>
      {:else if videosError}
        <p class="warn">{videosError}</p>
      {:else}
        <p class="empty">asking pand for videos…</p>
      {/if}
    </Section>
    </div>
  {/if}

  <div class="keys"><Keys {kind} /></div>

  <footer>
    {#if health?.pand}
      pand {health.pand.version} · {health.pand_url.replace('http://', '')}
      <br />
      <!-- Whether pand knows who is asking: only when the owner started this
           server himself (goodlux, 2026-11-16). -->
      <span title={health.caller ? JSON.stringify(health.caller) : (health.identity_note ?? '')}>
        caller {callerLine(health.caller) ?? 'unknown'}
      </span>
    {:else if health}
      <span class="warn">{health.error ?? 'pand is not answering'}</span>
    {/if}
  </footer>
</nav>

<style>
  nav {
    border-right: 1px solid var(--rule);
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
  }
  ul { list-style: none; margin: 0 -0.9rem; padding: 0; }
  li button {
    display: flex;
    flex-direction: row;
    justify-content: space-between;
    align-items: baseline;
    gap: 0.5rem;
    width: 100%;
    text-align: left;
    border: 0;
    padding: 0.3rem 0.9rem;
    background: none;
  }
  li button:hover:not(:disabled) { background: var(--paper-tint); color: var(--ink); }
  li button.on, li button.on:hover:not(:disabled) { background: var(--sel); color: var(--sel-ink); }
  li button.on .n { color: var(--ink-soft); }
  .name { font-family: var(--display); font-size: 0.95rem; }
  .setlist .name { font-family: var(--mono); font-size: 0.74rem; overflow-wrap: anywhere; }
  .setlist .name.all { font-family: var(--display); font-size: 0.9rem; }
  .n { font-size: 0.7rem; color: var(--ink-faint); }
  .setlist { overflow-y: auto; flex: 1; min-height: 0; }
  .find { padding: 0.5rem 0.9rem; border-bottom: 1px solid var(--rule); }
  input {
    width: 100%;
    font: inherit;
    font-size: 0.8rem;
    padding: 0.2rem 0.4rem;
    background: var(--paper-tint);
    color: var(--ink);
    border: 1px solid var(--rule-strong);
  }
  /* Month and day rows: one line each, so a closed month costs one line. */
  li button.fold { justify-content: flex-start; gap: 0.35rem; padding: 0.22rem 0.9rem; }
  .fold .tri { width: 0.7rem; color: var(--ink-faint); font-size: 0.7rem; }
  .fold .t { flex: 1; }
  .fold .c { font-size: 0.7rem; color: var(--ink-faint); }
  .month { font-family: var(--display); font-size: 0.9rem; border-top: 1px solid var(--rule) !important; }
  .dayrow { padding-left: 1.6rem !important; font-size: 0.78rem; color: var(--ink-soft); }
  .tree li button.set { padding-left: 2.6rem; }
  .more { font-size: 0.75rem; color: var(--ink-soft); text-decoration: underline; }
  .empty { color: var(--ink-faint); font-size: 0.8rem; margin: 0; padding: 0.2rem 0.9rem; }
  .warn { color: var(--warn); font-size: 0.8rem; margin: 0; }
  .hit {
    display: flex;
    align-items: baseline;
    gap: 0.35rem;
    width: 100%;
    margin-top: 0.4rem;
    padding: 0.25rem 0.4rem;
    font-size: 0.78rem;
    text-align: left;
    background: var(--sel);
    color: var(--sel-ink);
    border: 1px solid var(--rule-strong);
  }
  .hit code { font-size: 0.78rem; }
  .hit .k { margin-left: auto; color: var(--ink-soft); }
  .nohit { padding: 0.4rem 0 0; }
  .keys { border-top: 1px solid var(--rule-strong); }
  footer { font-size: 0.7rem; color: var(--ink-faint); padding: 0.5rem 0.9rem; border-top: 1px solid var(--rule); }
</style>
