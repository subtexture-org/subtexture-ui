<script lang="ts">
  // The git-lex section: every repo gitlexd holds, and the whole-repo spiral
  // of each. Ported from git-lex-ui. Talks only to /api/gitlex, which talks
  // only to gitlexd.
  import Edge from '../../shared/Edge.svelte'
  import { sides, toggleSides } from '../../shared/sides.svelte'
  import { api } from './api'
  import type { SoulsResponse, SoulRow } from './types'
  import { readHash as readAddress, writeHash as writeAddress } from '../../shared/hash'
  import { who } from '../../shared/who.svelte'
  import { untrack } from 'svelte'
  import type { SectionProps } from '../../shared/sections'
  import {
    loadLayout, Adjacency, trackPoints, neighbourhoodPositions, edgesToDraw,
    computeStates, type LayoutMeta,
  } from './graph'
  import type { GraphRenderer } from './renderer'
  import LeftRail from './LeftRail.svelte'
  import Stage from './Stage.svelte'
  import Inspector from './Inspector.svelte'
  import type { FileText, SyncState } from './types'

  let { active }: SectionProps = $props()

  let data = $state<SoulsResponse | null>(null)
  let error = $state<string | null>(null)
  let busy = $state<string | null>(null)

  let current = $state<SoulRow | null>(null)
  let meta = $state<LayoutMeta | null>(null)
  let buffer = $state<ArrayBuffer | null>(null)
  let adj = $state<Adjacency | null>(null)
  let spiralPositions = $state<Float32Array | null>(null)
  let layoutErr = $state<string | null>(null)

  let visibleClasses = $state<Set<number>>(new Set())
  let visiblePredicates = $state<Set<number>>(new Set())
  let search = $state('')
  let selected = $state<number | null>(null)

  // --- the document ---------------------------------------------------------
  //
  // Read into the right rail's document tab. It used to float over the stage,
  // which put the prose on top of the graph it was opened from.
  let docFile = $state<FileText | null>(null)
  let docLoading = $state(false)

  /** The repo-relative path a File IRI carries.
   *
   *  `https://subtexture.org/<org>/<store>/git-lex/File/Soul/Note/x.md` ->
   *  `Soul/Note/x.md`, whatever store the address is in.
   *  Null for anything that is not a File IRI — a Thing has no path, because
   *  a Thing is not a file. */
  const FILE_MARK = '/git-lex/File/'
  function pathOf(id: string): string | null {
    const at = id.startsWith('https://subtexture.org/') ? id.indexOf(FILE_MARK) : -1
    return at < 0 ? null : decodeURIComponent(id.slice(at + FILE_MARK.length))
  }

  $effect(() => {
    const g = current?.id ?? null
    const d = meta && selected !== null ? meta.docs[selected] : null
    const rel = d ? pathOf(d.id) : null
    if (!g || !rel) {
      docFile = null
      return
    }
    let cancelled = false
    docLoading = true
    api.file(g, rel).then((f) => {
      if (!cancelled) {
        docFile = f
        docLoading = false
      }
    })
    return () => {
      cancelled = true
    }
  })
  let view = $state<'spiral' | 'neighbourhood'>('spiral')

  let centreOn = $state<number | null>(null)
  let hops = 2

  async function loadRepos() {
    try {
      data = await api.souls()
      error = null
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    }
  }

  // --- sync ---------------------------------------------------------------
  let syncs = $state<Record<string, SyncState>>({})
  let syncTimer: ReturnType<typeof setInterval> | null = null

  async function pollSyncs() {
    try {
      const next = await api.syncs()
      // A sync that just finished changes what the list and the open graph
      // should say, so refresh both when any running entry stops running.
      const finished = Object.entries(syncs).filter(
        ([g, st]) => st.state === 'running' && next[g] && next[g].state !== 'running',
      )
      syncs = next
      if (finished.length) {
        await loadRepos()
        const open = current
        if (open && finished.some(([g]) => g === open.id)) {
          const fresh = data?.souls.find((x) => x.id === open.id)
          await openRepo(fresh ?? open)
        }
      }
      if (!Object.values(next).some((st) => st.state === 'running') && syncTimer) {
        clearInterval(syncTimer)
        syncTimer = null
      }
    } catch { /* the next tick will say so */ }
  }

  async function startSync(repo: SoulRow) {
    try {
      await api.sync(repo.id)
      syncs = { ...syncs, [repo.id]: { state: 'running', started_ms: Date.now() } }
      if (!syncTimer) syncTimer = setInterval(pollSyncs, 2000)
    } catch (e) {
      syncs = {
        ...syncs,
        [repo.id]: { state: 'failed', ms: 0, message: e instanceof Error ? e.message : String(e) },
      }
    }
  }

  $effect(() => {
    loadRepos()
    pollSyncs()
    // The list is asked again, never remembered: a graph that synced or fell
    // behind while the page was open says so.
    const t = setInterval(loadRepos, 15000)
    return () => {
      clearInterval(t)
      if (syncTimer) clearInterval(syncTimer)
    }
  })

  async function openRepo(repo: SoulRow) {
    busy = repo.id
    layoutErr = null
    // Keep the open document across a reload of the same repo, e.g. after a
    // sync finishes.
    const keepDoc = current?.id === repo.id && meta && selected !== null ? meta.docs[selected].id : null
    try {
      const sameRepo = current?.id === repo.id
      current = repo
      writeUrl(repo, null)

      meta = null
      buffer = null
      selected = null
      if (!sameRepo) search = ''
      view = 'spiral'

      // One view for every repo: each markdown file, coloured by its kit
      // type where it has one and by its folder where it does not
      // (per goodlux). There used to be a base view and a typed view,
      // and a small corpus with a kit installed but nothing typed opened in
      // the empty one.
      const l = await loadLayout(repo.id)
      meta = l.meta
      buffer = l.buffer
      adj = new Adjacency(l.meta.node_count, new Uint32Array(
        l.buffer.slice(l.meta.offsets.edges, l.meta.offsets.edges + l.meta.offsets.edges_bytes),
      ))
      spiralPositions = new Float32Array(
        l.buffer.slice(l.meta.offsets.positions, l.meta.offsets.positions + l.meta.offsets.positions_bytes),
      )
      visibleClasses = new Set(l.meta.classes.map((_, i) => i))
      visiblePredicates = new Set(l.meta.predicates.map((_, i) => i))

      // #gitlex/<soul>/<doc>/<links>: links (linksTo,relatedToId) restricts
      // the drawn link kinds, so a filtered reading of a soul is a thing you
      // can send someone rather than a set of clicks you have to describe.
      const [, , hashDoc, wantLinks] = readAddress('gitlex')
      if (wantLinks) {
        const names = new Set(wantLinks.split(',').map((x) => x.trim()).filter(Boolean))
        const picked = l.meta.predicates
          .map((p, i) => [p, i] as const)
          .filter(([p]) => names.has(p.name) || names.has(p.uri))
          .map(([, i]) => i)
        // An unmatched name leaves the filter alone rather than blanking the
        // stage: a typo should not look like a soul with no links.
        if (picked.length) visiblePredicates = new Set(picked)
      }

      const wantDoc = keepDoc ?? (hashDoc || null)
      if (wantDoc) {
        const i = l.meta.docs.findIndex((d) => d.id === wantDoc)
        if (i >= 0) {
          selected = i
          centreOn = i
          queueMicrotask(() => (centreOn = null))
        }
      }
      writeUrl(repo, selected)
    } catch (e) {
      layoutErr = e instanceof Error ? e.message : String(e)
    } finally {
      busy = null
    }
  }

  // Open whatever the URL names, so a link to a soul is a real address.
  $effect(() => {
    if (!data || current) return
    const [org, store] = readAddress('gitlex')
    const repo = org && store ? data.souls.find((r) => r.id === `${org}/${store}`) : null
    if (repo) openRepo(repo)
  })

  // Follow the familiar chosen in the shell's sidebar. One gitlexd does not
  // hold leaves the stage empty, with a line saying so.
  $effect(() => {
    const id = who.id
    if (!data) return
    untrack(() => {
      if (current?.id === id) return
      const repo = data!.souls.find((r) => r.id === id)
      if (repo) openRepo(repo)
      else {
        current = null
        meta = null
        buffer = null
        selected = null
      }
    })
  })

  // Tab puts both side panels away or brings them back, as in every
  // section.
  function onkey(e: KeyboardEvent) {
    if (!active) return
    const t = e.target as HTMLElement
    if (t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA') return
    if (e.key === 'Tab' && !(e.metaKey || e.ctrlKey || e.altKey)) {
      e.preventDefault()
      toggleSides()
    }
  }

  // The stage sizes itself on window resize, so it has to be told when the
  // section is shown again after being hidden, or a side panel comes or
  // goes.
  $effect(() => {
    void sides.left
    void sides.right
    if (active) requestAnimationFrame(() => window.dispatchEvent(new Event('resize')))
  })

  const neighbourhood = $derived(
    view === 'neighbourhood' && meta && adj && selected !== null
      ? neighbourhoodPositions(meta.node_count, adj, selected, hops)
      : null,
  )

  const computed = $derived(
    meta
      ? computeStates({
          n: meta.node_count,
          docs: meta.docs,
          visibleClasses,
          search: search.trim().toLowerCase(),
          selected,
          restrictTo: neighbourhood ? neighbourhood.members : null,
        })
      : null,
  )

  const positions = $derived(neighbourhood ? neighbourhood.positions : spiralPositions)
  const track = $derived(view === 'spiral' && meta ? trackPoints(meta.turns) : null)
  const allEdges = $derived(
    buffer && meta
      ? new Uint32Array(buffer.slice(meta.offsets.edges, meta.offsets.edges + meta.offsets.edges_bytes))
      : null,
  )
  const edgePredicates = $derived(
    buffer && meta
      ? new Uint16Array(
          buffer.slice(
            meta.offsets.edge_predicates,
            meta.offsets.edge_predicates + meta.offsets.edge_predicates_bytes,
          ),
        )
      : null,
  )
  const edgeSubset = $derived(
    allEdges && edgePredicates && meta
      ? edgesToDraw(
          allEdges,
          edgePredicates,
          visiblePredicates.size === meta.predicates.length ? null : visiblePredicates,
          neighbourhood ? neighbourhood.members : null,
          computed?.states ?? null,
        )
      : null,
  )

  /** A document is addressable, not just reachable by clicking. The soul is
   *  named by its squad and username and the document by its URI, so a link to
   *  "this exact row in this exact soul" survives being pasted to someone
   *  else. */
  function writeUrl(repo: SoulRow | null, doc: number | null) {
    if (!repo) return
    const links =
      meta && visiblePredicates.size < meta.predicates.length
        ? meta.predicates.filter((_, i) => visiblePredicates.has(i)).map((p) => p.name).join(',')
        : ''
    writeAddress('gitlex', [...repo.id.split('/'), doc !== null && meta ? meta.docs[doc].id : '', links])
  }

  function select(i: number | null) {
    selected = i
    centreOn = null
    writeUrl(current, i)
  }
  function selectAndCentre(i: number) {
    selected = i
    centreOn = i
    writeUrl(current, i)
    // Reset so the same node can be centred on twice in a row.
    queueMicrotask(() => (centreOn = null))
  }
  function toggleClass(i: number) {
    const next = new Set(visibleClasses)
    if (next.has(i)) next.delete(i)
    else next.add(i)
    visibleClasses = next
  }
  function onlyClass(i: number) {
    visibleClasses = new Set([i])
  }
  function allClasses() {
    visibleClasses = new Set((meta?.classes ?? []).map((_, i) => i))
  }
  function togglePredicate(i: number) {
    const next = new Set(visiblePredicates)
    if (next.has(i)) next.delete(i)
    else next.add(i)
    visiblePredicates = next
    writeUrl(current, selected)
  }
  function onlyPredicate(i: number) {
    visiblePredicates = new Set([i])
    writeUrl(current, selected)
  }
  function allPredicates() {
    visiblePredicates = new Set((meta?.predicates ?? []).map((_, i) => i))
    writeUrl(current, selected)
  }
  function setView(v: 'spiral' | 'neighbourhood') {
    view = v
  }
  function onReady(_r: GraphRenderer) { /* renderer owned by the stage */ }
</script>

<svelte:window onkeydown={onkey} />

<div class="app" class:no-left={!sides.left} class:no-right={!sides.right}>
  <header class="top">
    {#if current}
      <span class="path" title={current.path}>{current.path}</span>
      {#if meta}
        <span class="head">commit {meta.head_sha.slice(0, 8)}</span>
      {/if}
    {:else}
      <span class="path">{who.id ? `${who.id.split('/')[1]} has no git-lex store` : 'no repo open'}</span>
    {/if}
    <span class="spacer"></span>
    {#if data}
      <span class="dropped">{data.souls.length} held by gitlexd</span>
    {/if}
  </header>

  {#if error}<div class="err">{error}</div>{/if}

  <Edge side="left" />
  <div class="left slot">
  <LeftRail
    {current}
    {busy}
    {meta}
    {visibleClasses}
    {search}
    matchCount={computed?.matches.length ?? 0}
    {view}
    hasSelection={selected !== null}
    {syncs}
    onsync={startSync}
    ontoggle={toggleClass}
    onlyclass={onlyClass}
    onallclasses={allClasses}
    onsearch={(s) => (search = s)}
    onview={setView}
    {visiblePredicates}
    ontogglepredicate={togglePredicate}
    onlypredicate={onlyPredicate}
    onallpredicates={allPredicates}
  />
  </div>

  <Stage
    {meta}
    {buffer}
    states={computed?.states ?? null}
    {track}
    {positions}
    {edgeSubset}
    {selected}
    {view}
    {centreOn}
    onselect={select}
    onready={onReady}
    syncState={current ? (syncs[current.id] ?? null) : null}
    onsync={() => current && startSync(current)}
    problem={layoutErr}
  />

  <div class="right slot">
  <Inspector
    repoId={current?.id ?? null}
    {meta}
    {adj}
    {selected}
    onselect={selectAndCentre}
    {docFile}
    {docLoading}
  />
  </div>
  <Edge side="right" />
</div>

<style>
  /* Fixed zones. The rails keep their home and their width; the stage takes
     what is left. Nothing here opens over the graph or moves when state
     changes — a control you have to re-find is a control you stop using. */
  .app {
    display: grid;
    --left: var(--left-w);
    --right: 26rem;
    grid-template-columns: var(--edge-w) var(--left) 1fr var(--right) var(--edge-w);
    grid-template-rows: auto 1fr;
    grid-template-areas:
      "top top  top   top   top"
      ".   left stage right .";
    height: 100%;
    overflow: hidden;
  }

  .app.no-left { --left: 0px; }
  .app.no-right { --right: 0px; }
  .left { grid-area: left; }
  .right { grid-area: right; }

  .top {
    grid-area: top;
    display: flex; align-items: baseline; gap: 0.7rem;
    padding: 0.4rem 0.7rem;
    border-bottom: 1px solid var(--rule-strong);
    font-size: 11px; color: var(--ink-faint);
  }
  .path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .head { font-variant-numeric: tabular-nums; }
  .spacer { flex: 1; }
  .dropped { white-space: nowrap; }

  .err {
    grid-column: 1 / -1;
    background: var(--paper-tint); color: var(--dead);
    border-bottom: 1px solid var(--rule);
    padding: 0.3rem 0.7rem; font-size: 11px;
  }
</style>
