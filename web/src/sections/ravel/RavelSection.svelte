<script lang="ts">
  // The ravel section: every soul's memory, as raveld keeps it. Ported from
  // ravel-ui. Talks only to /api/ravel, which talks only to raveld.
  import Edge from '../../shared/Edge.svelte'
  import { sides, toggleSides } from '../../shared/sides.svelte'
  import { onMount, untrack } from 'svelte'
  import { who } from '../../shared/who.svelte'
  import LeftRail from './LeftRail.svelte'
  import Timeline from './Timeline.svelte'
  import Inspector from './Inspector.svelte'
  import { getSouls, getHealth, getTree, getNode, getWake, search as runSearch } from './api'
  import type { Soul, Tree, NodeView, Health, Hit, Wake } from './api'
  import { count, day } from './format'
  import { readHash as readAddress, writeHash as writeAddress } from '../../shared/hash'
  import type { SectionProps } from '../../shared/sections'

  let { active }: SectionProps = $props()

  let souls = $state<Soul[]>([])
  let soulsError = $state<string | null>(null)
  let health = $state<Health | null>(null)
  let current = $state<Soul | null>(null)
  let tree = $state<Tree | null>(null)
  let treeError = $state<string | null>(null)
  let loadingTree = $state(false)
  let selected = $state<string | null>(null)
  let node = $state<NodeView | null>(null)
  let nodeError = $state<string | null>(null)
  let loadingNode = $state(false)
  let query = $state('')
  let hits = $state<Hit[]>([])
  let truncated = $state(false)
  let searching = $state(false)
  let timeline = $state<ReturnType<typeof Timeline> | null>(null)
  let wake = $state<Wake | null>(null)
  let wakeError = $state<string | null>(null)
  let showWake = $state(readPref())

  function readPref(): boolean {
    try {
      return localStorage.getItem('ravel.wake') !== 'off'
    } catch {
      return true
    }
  }
  function toggleWake() {
    showWake = !showWake
    try {
      localStorage.setItem('ravel.wake', showWake ? 'on' : 'off')
    } catch {}
  }

  const hitSet = $derived(new Set(hits.map((h) => h.id)))

  // One cache per soul: hovering a tick and then clicking it asks once.
  let cache = new Map<string, Promise<NodeView>>()
  function fetchNode(id: string): Promise<NodeView> {
    const soul = current?.id
    if (!soul) return Promise.reject(new Error('no soul'))
    let p = cache.get(id)
    if (!p) {
      p = getNode(soul, id)
      p.catch(() => cache.delete(id))
      cache.set(id, p)
    }
    return p
  }

  // The address bar carries the soul and the selection, so a view of a
  // memory is something you can send someone: #ravel/<org>/<soul>/<node>.
  function writeHash() {
    writeAddress('ravel', [...(current?.id.split('/') ?? ['', '']), selected])
  }
  function readHash(): [string | null, string | null] {
    const [o, s, n] = readAddress('ravel')
    return [o && s ? `${o}/${s}` : null, n || null]
  }

  // Follow the familiar chosen in the shell's sidebar. One ravel does not
  // hold leaves the page empty, with a line saying so.
  let soulsReady = $state(false)
  $effect(() => {
    const id = who.id
    if (!soulsReady) return
    untrack(() => {
      if (current?.id === id) return
      const s = souls.find((x) => x.id === id)
      if (s) pick(s)
      else {
        current = null
        tree = null
        treeError = null
        selected = null
        node = null
      }
    })
  })

  async function pick(s: Soul, keep: string | null = null) {
    if (current?.id === s.id && tree) return
    current = s
    tree = null
    treeError = null
    selected = null
    node = null
    hits = []
    query = ''
    cache = new Map()
    wake = null
    wakeError = null
    loadingTree = true
    writeHash()
    getWake(s.id)
      .then((w) => {
        if (current?.id === s.id) wake = w
      })
      .catch((e) => {
        if (current?.id === s.id) wakeError = (e as Error).message
      })
    try {
      const t = await getTree(s.id)
      if (current?.id !== s.id) return
      tree = t
      if (keep && t.ids.includes(keep)) {
        select(keep)
        queueMicrotask(() => timeline?.reveal(keep))
      }
    } catch (e) {
      if (current?.id === s.id) treeError = (e as Error).message
    } finally {
      if (current?.id === s.id) loadingTree = false
    }
  }

  async function select(id: string | null) {
    selected = id
    node = null
    nodeError = null
    writeHash()
    if (!id) return
    loadingNode = true
    try {
      const n = await fetchNode(id)
      if (selected === id) node = n
    } catch (e) {
      if (selected === id) nodeError = (e as Error).message
    } finally {
      if (selected === id) loadingNode = false
    }
  }

  function selectAndReveal(id: string) {
    select(id)
    timeline?.reveal(id)
  }

  let searchSeq = 0
  async function onsearch(q: string) {
    query = q.trim()
    const soul = current?.id
    if (!soul || query.length < 2) {
      hits = []
      truncated = false
      return
    }
    const seq = ++searchSeq
    searching = true
    try {
      const r = await runSearch(soul, query)
      if (seq !== searchSeq) return
      hits = r.hits
      truncated = r.truncated
    } catch {
      if (seq === searchSeq) hits = []
    } finally {
      if (seq === searchSeq) searching = false
    }
  }

  function onkey(e: KeyboardEvent) {
    if (!active) return
    if ((e.target as HTMLElement)?.tagName === 'INPUT') return
    if (e.key === 'Escape') select(null)
    if (e.key === 'Tab' && !(e.metaKey || e.ctrlKey || e.altKey)) {
      e.preventDefault()
      toggleSides()
    }
  }

  onMount(() => {
    const poll = async () => {
      try {
        health = await getHealth()
      } catch (e) {
        health = { raveld: null, raveld_url: '', error: (e as Error).message }
      }
    }
    poll()
    const iv = setInterval(poll, 15000)
    ;(async () => {
      try {
        souls = await getSouls()
      } catch (e) {
        soulsError = (e as Error).message
        return
      }
      const [s, n] = readHash()
      const want = souls.find((x) => x.id === (s ?? who.id))
      if (want) pick(want, s === want.id ? n : null)
      soulsReady = true
    })()
    return () => clearInterval(iv)
  })
</script>

<svelte:window onkeydown={onkey} />

<div class="page" class:no-left={!sides.left} class:no-right={!sides.right}>
  <header class="top">
    {#if current}
      <span class="meta">{current.path}</span>
      {#if tree}
        <span class="meta right">
          {count(current.memories)} memories · {count(current.summaries)} summaries · {day(current.first)} → {day(
            current.last,
          )}
        </span>
      {/if}
    {/if}
  </header>

  <Edge side="left" />
  <div class="left slot">
  <LeftRail
    {health}
    {current}
    {query}
    {hits}
    {truncated}
    {searching}
    {selected}
    {onsearch}
    onhit={(h) => selectAndReveal(h.id)}
  />
  </div>

  <main>
    {#if soulsError}
      <p class="state warn">Could not list souls: {soulsError}</p>
    {:else if soulsReady && !current && who.id}
      <p class="state">{who.id.split('/')[1]} has no ravel store.</p>
    {:else if treeError}
      <p class="state warn">{treeError}</p>
    {:else if loadingTree}
      <p class="state">reading {current?.name}'s memory tree…</p>
    {:else if tree}
      <Timeline
        bind:this={timeline}
        {tree}
        {selected}
        hits={hitSet}
        onselect={select}
        {fetchNode}
        wake={showWake && wake ? wake.lines : null}
      />
      <div class="wakebar">
        <label>
          <input type="checkbox" checked={showWake} onchange={toggleWake} />
          what {current?.name} wakes up with
        </label>
        {#if wake}
          <span class="ramp" aria-hidden="true"></span><span class="sub">older → now</span>
        {:else if wakeError}
          <span class="sub warn">{wakeError}</span>
        {/if}
      </div>
    {:else}
      <p class="state">pick a soul</p>
    {/if}
  </main>

  <div class="right slot">
  <Inspector
    {tree}
    wake={wake}
    {selected}
    {node}
    loading={loadingNode}
    error={nodeError}
    onselect={selectAndReveal}
  />
  </div>
  <Edge side="right" />
</div>

<style>
  .page {
    display: grid;
    --left: var(--left-w);
    --right: 26rem;
    grid-template-columns: var(--edge-w) var(--left) 1fr var(--right) var(--edge-w);
    grid-template-rows: auto 1fr;
    height: 100%;
  }
  .page.no-left { --left: 0px; }
  .page.no-right { --right: 0px; }
  .left { grid-column: 2; grid-row: 2; }
  .right { grid-column: 4; grid-row: 2; }
  .top {
    grid-column: 1 / -1;
    display: flex;
    align-items: baseline;
    gap: 0.9rem;
    padding: 0.45rem 0.9rem;
    border-bottom: 1px solid var(--rule-strong);
    white-space: nowrap;
    overflow: hidden;
  }
  .meta { font-size: 0.75rem; color: var(--ink-faint); overflow: hidden; text-overflow: ellipsis; }
  .right { flex: 1; text-align: right; color: var(--ink-soft); }
  main { grid-column: 3; grid-row: 2; position: relative; min-width: 0; min-height: 0; }
  .state { padding: 2rem; color: var(--ink-soft); }
  .wakebar {
    position: absolute;
    left: 74px;
    top: 4px;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: 0.72rem;
    color: var(--ink-soft);
    background: var(--paper);
    padding: 0 0.4rem 0 0;
  }
  .wakebar label { display: flex; align-items: center; gap: 0.35rem; cursor: pointer; }
  .ramp {
    width: 4.5rem;
    height: 0.55rem;
    background: linear-gradient(90deg, #bd763a, #c49b46, #b6c455, #5fc05a);
  }
  .sub { color: var(--ink-faint); }
  .warn { color: var(--warn); white-space: pre-wrap; }
</style>
