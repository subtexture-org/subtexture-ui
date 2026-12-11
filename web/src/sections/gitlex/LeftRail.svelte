<script lang="ts">
  import type { SoulRow, SyncState } from './types'
  import type { LayoutMeta } from './graph'
  import { kitLabel, ago } from './format'

  interface Props {
    repos: SoulRow[]
    current: SoulRow | null
    busy: string | null
    meta: LayoutMeta | null
    visibleClasses: Set<number>
    search: string
    matchCount: number
    view: 'spiral' | 'neighbourhood'
    hasSelection: boolean
    onpick: (r: SoulRow) => void
    syncs: Record<string, SyncState>
    onsync: (r: SoulRow) => void
    ontoggle: (i: number) => void
    onlyclass: (i: number) => void
    onallclasses: () => void
    onsearch: (s: string) => void
    onview: (v: 'spiral' | 'neighbourhood') => void
    visiblePredicates: Set<number>
    ontogglepredicate: (i: number) => void
    onlypredicate: (i: number) => void
    onallpredicates: () => void
  }
  let {
    repos, current, busy, meta, syncs, onsync, visibleClasses, search, matchCount,
    view, hasSelection, onpick, ontoggle, onlyclass, onallclasses, onsearch, onview,
    visiblePredicates, ontogglepredicate, onlypredicate, onallpredicates,
  }: Props = $props()

  /** The freshness marker for one row: what to draw, and what it means.
   *
   *  Read from gitlexd's own answer. Without the repo's HEAD (not reported
   *  by gitlexd yet), a healthy soul shows nothing rather than claiming to be
   *  current: `synced` names the commit it is built to in the tooltip. */
  function stale(r: SoulRow): { mark: string; cls: string; title: string } | null {
    const g = r.graph
    if (!g) return null
    switch (g.state) {
      case 'current':
        return null
      case 'synced':
        return null
      case 'behind': {
        const n = g.commits
        return {
          mark: n === null ? '\u21ba?' : `\u21ba${n}`,
          cls: 'behind',
          title:
            n === null
              ? `the graph was built at ${g.sha.slice(0, 8)}, and gitlexd could not count how far HEAD has moved past it`
              : `the graph is ${n} commit${n === 1 ? '' : 's'} behind this repo. It was built at ${g.sha.slice(0, 8)}.`,
        }
      }
      case 'syncing':
        return { mark: '\u2026', cls: 'unknown', title: 'gitlexd is syncing this soul now' }
      case 'error':
        return { mark: '\u26a0', cls: 'behind', title: `gitlexd reports: ${g.message}` }
      case 'empty':
        return { mark: '\u2013', cls: 'unknown', title: 'no graph yet — gitlexd has not synced this soul' }
    }
  }

  function freshTitle(r: SoulRow): string {
    const g = r.graph
    const built = r.synced_to ? `graph built to ${r.synced_to.slice(0, 8)}` : 'no graph yet'
    return g?.state === 'synced' ? `${built}; gitlexd does not report the repo's HEAD yet, so how far behind it is cannot be shown` : built
  }

  /** The list, split by which kit each repo runs.
   *
   *  Every repo runs the base kit — `git lex init` installs it — so base is
   *  not a group of its own that other repos sit outside of; it is the floor
   *  they all stand on. The groups are what sits on top of it: nothing (base
   *  only), the soul kit, or some other kit (per goodlux). A repo
   *  with no kit recorded at all is counted as base only, because that is
   *  what it can be drawn as.
   *
   *  Souls are the only repos that add optional kits (copia, pool, pan,
   *  ravel). That is normal, not a fourth kind of repo, so those kits are
   *  written on the row rather than splitting the group. */
  type GroupKey = 'base' | 'soul' | 'other'
  const GROUPS: { key: GroupKey; label: string; note: string }[] = [
    { key: 'base', label: 'base only', note: 'markdown in git with only the base kit — every file drawn, coloured by folder' },
    { key: 'soul', label: 'soul kit', note: 'the soul kit on top of base — journal, notes, pursuits' },
    { key: 'other', label: 'other kit', note: 'a kit other than soul on top of base' },
  ]
  function groupOf(r: SoulRow): GroupKey {
    const f = r.family
    if (!f || f.family === 'plain') return 'base'
    if (f.family === 'soul') return 'soul'
    return f.kit === 'base' ? 'base' : 'other'
  }
  let grouped = $derived(
    GROUPS.map((g) => ({ ...g, rows: repos.filter((r) => groupOf(r) === g.key) }))
      .filter((g) => g.rows.length > 0),
  )

  /** The text on the right of a row: the kits it adds beyond its group.
   *
   *  A soul row names its optional kits, not "soul", which the heading
   *  already says. Ravel is left off: every soul on this machine carries it,
   *  so naming it tells rows apart by nothing. It stays in the tooltip. */
  function kitText(r: SoulRow): string {
    const g = groupOf(r)
    if (g === 'other') return kitLabel(r.kit)
    if (g === 'base') return ''
    return r.optional_kits.map(kitLabel).filter((k) => k !== 'ravel').join(' · ')
  }
  function kitTitle(r: SoulRow): string {
    const all = [r.kit ?? 'no kit recorded', ...r.optional_kits]
    return all.join('\n')
  }

  // Groups fold. What is folded is remembered per browser — a convenience,
  // so a failure to store it only means everything opens expanded.
  const FOLD_KEY = 'gitlex.folded-groups'
  function loadFolded(): Set<string> {
    try {
      return new Set(JSON.parse(localStorage.getItem(FOLD_KEY) ?? '[]'))
    } catch {
      return new Set()
    }
  }
  let folded = $state<Set<string>>(loadFolded())
  function toggleGroup(key: string) {
    const next = new Set(folded)
    if (next.has(key)) next.delete(key)
    else next.add(key)
    folded = next
    try { localStorage.setItem(FOLD_KEY, JSON.stringify([...next])) } catch { /* private window */ }
  }

  /** Whether this row should offer a sync: anything gitlexd does not
   *  report as current, since "cannot tell" is a reason to offer the fix. */
  function needsSync(r: SoulRow): boolean {
    const st = r.graph?.state
    return st === 'behind' || st === 'error' || st === 'empty'
  }

  /** The per-row dot: can this soul be drawn right now. */
  function dot(r: SoulRow): string {
    const st = r.graph?.state
    if (st === 'syncing') return 'starting'
    if (st === 'error') return 'bad'
    if (st === 'empty') return ''
    return 'on'
  }
</script>

<aside class="rail">
  <section class="block">
    <h2>repos <span class="n">{repos.length}</span></h2>
    <ul class="repos">
      {#each grouped as g (g.key)}
        <li class="grouphead">
          <button class="fold" title={g.note} aria-expanded={!folded.has(g.key)} onclick={() => toggleGroup(g.key)}>
            <span class="caret">{folded.has(g.key) ? '\u25b8' : '\u25be'}</span>{g.label}
            <span class="gn">{g.rows.length}</span>
          </button>
        </li>
      {#if !folded.has(g.key)}
      {#each g.rows as r (r.id)}
        <li>
          <button
            class="repo"
            class:active={current?.id === r.id}
            disabled={busy === r.id || !!r.unreachable}
            title={r.unreachable ?? undefined}
            onclick={() => onpick(r)}
          >
            <span class="status {dot(r)}"></span>
            <span class="rname">{r.name}</span>
            <span class="rkit" title={kitTitle(r)}>{kitText(r)}</span>
            {#if stale(r)}
              {@const st = stale(r)!}
              <span class="rstale {st.cls}" title={st.title}>{st.mark}</span>
            {/if}
            <span class="rwhen" title="{freshTitle(r)}; newest commit {r.last_commit ?? 'unknown'}">
              {ago(r.last_commit)}
            </span>
          </button>
          {#if needsSync(r)}
            {@const sy = syncs[r.id]}
            <button
              class="sync"
              class:running={sy?.state === 'running'}
              class:failed={sy?.state === 'failed'}
              disabled={sy?.state === 'running'}
              title={sy?.state === 'running'
                ? 'gitlexd is rebuilding the graph from this repo — a large one takes a few minutes'
                : sy?.state === 'failed'
                  ? `last sync failed: ${sy.message}`
                  : 'ask gitlexd to sync — rebuilds the graph from commits that already exist, writes no commit of its own'}
              onclick={() => onsync(r)}
            >{sy?.state === 'running' ? '\u2026' : sy?.state === 'failed' ? 'retry' : 'sync'}</button>
          {/if}
        </li>
      {/each}
      {/if}
      {/each}
    </ul>
    <p class="foot">newest commit first, as of the commit each graph is built to</p>
  </section>

  <section class="block">
    <h2>view</h2>
    <!-- How it is laid out. -->
    <div class="views">
      <button class:on={view === 'spiral'} onclick={() => onview('spiral')}>whole repo</button>
      <button
        class:on={view === 'neighbourhood'}
        disabled={!hasSelection}
        title={hasSelection ? '' : 'select a node first'}
        onclick={() => onview('neighbourhood')}
      >neighbourhood</button>
    </div>
  </section>

  <section class="block">
    <h2>find</h2>
    <input
      class="search"
      type="search"
      placeholder="label or id…"
      value={search}
      oninput={(e) => onsearch((e.currentTarget as HTMLInputElement).value)}
    />
    {#if search}
      <p class="foot" class:none={matchCount === 0}>
        {matchCount} {matchCount === 1 ? 'match' : 'matches'}
        {#if matchCount === 0}— nothing on the stage is hidden by this, only dimmed{/if}
      </p>
    {/if}
  </section>

  <section class="block grow">
    <h2>
      <!-- One legend: kit types first, then the folders of files no kit
           has typed. A folder entry ends in a slash. -->
      types · folders
      {#if meta}<span class="n">{meta.classes.length}</span>{/if}
      <button class="all" onclick={onallclasses}>all</button>
    </h2>
    {#if meta}
      <ul class="classes">
        {#each meta.classes as c, i (c.uri)}
          <li>
            <button
              class="cls"
              class:off={!visibleClasses.has(i)}
              onclick={() => ontoggle(i)}
              title={c.uri}
            >
              <span class="swatch" style="background:{c.color}"></span>
              <span class="cname">{c.name}</span>
              <span class="ccount">{c.count}</span>
            </button>
            <button class="only" onclick={() => onlyclass(i)} title={c.name.endsWith('/') ? 'show only this folder' : 'show only this type'}>only</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="foot">no repo open</p>
    {/if}
  </section>

  <!-- Link kinds. Separate from classes because they answer a different
       question: classes are what a document IS, predicates are how documents
       are JOINED, and on a soul where one predicate is 80% of the links the
       picture is unreadable until you can switch it off. -->
  <section class="block grow">
    <h2>
      link kinds
      {#if meta}<span class="n">{meta.predicates.length}</span>{/if}
      <button class="all" onclick={onallpredicates}>all</button>
    </h2>
    {#if meta && meta.predicates.length}
      <ul class="classes">
        {#each meta.predicates as p, i (p.uri)}
          <li>
            <button
              class="cls"
              class:off={!visiblePredicates.has(i)}
              onclick={() => ontogglepredicate(i)}
              title={p.uri}
            >
              <span class="tick">{visiblePredicates.has(i) ? '\u25a0' : '\u25a1'}</span>
              <span class="cname">{p.name}</span>
              <span class="ccount">{p.count}</span>
            </button>
            <button class="only" onclick={() => onlypredicate(i)} title="show only this kind">only</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="foot">no links drawn</p>
    {/if}
  </section>
</aside>

<style>
  .rail {
    grid-area: left;
    border-right: 1px solid var(--rule);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--paper);
  }
  .block { border-bottom: 1px solid var(--rule); padding: 0.6rem 0.7rem; min-height: 0; }
  .block.grow { flex: 1; display: flex; flex-direction: column; overflow: hidden; }

  h2 {
    font-family: var(--mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--ink-faint);
    margin: 0 0 0.4rem;
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  .n { color: var(--ink-faint); }
  .all {
    margin-left: auto; border: none; background: none; padding: 0;
    font-size: 10px; text-transform: uppercase; letter-spacing: 0.08em;
    text-decoration: underline; color: var(--ink-faint);
  }
  .all:hover { background: none; color: var(--ink); }

  ul { list-style: none; margin: 0; padding: 0; }
  .repos { max-height: 34vh; overflow-y: auto; }
  /* Segments the list without competing with the rows. The count matters as
     much as the name: "markdown 1" says the base case is present and rare,
     which a bare heading would not. */
  .grouphead { border-bottom: 1px solid var(--rule); margin: 0.35rem 0 0.15rem; }
  .grouphead:first-child { margin-top: 0; }
  .fold {
    display: flex; align-items: baseline; gap: 0.3rem; width: 100%;
    border: none; background: none; padding: 0.15rem 0.3rem; text-align: left;
    font-size: 9px; letter-spacing: 0.09em; text-transform: uppercase;
    color: var(--ink-faint);
  }
  .fold:hover { background: none; color: var(--ink); }
  .caret { width: 0.7rem; }
  .gn { margin-left: auto; font-variant-numeric: tabular-nums; }

  .repo {
    display: grid;
    grid-template-columns: 8px 1fr auto;
    grid-template-areas: "s n k" "s w g";
    gap: 0 0.4rem;
    width: 100%;
    text-align: left;
    border: none;
    background: none;
    padding: 0.25rem 0.3rem;
    font-size: 12px;
  }
  .repo:hover:not(:disabled) { background: var(--paper-tint); color: inherit; }
  .repo.active { background: var(--sel); color: var(--sel-ink); }
  .repo.active .rkit, .repo.active .rwhen { color: var(--ink-soft); }

  .status { grid-area: s; width: 6px; height: 6px; border-radius: 50%; margin-top: 5px; background: transparent; border: 1px solid var(--rule); }
  .status.on { background: var(--live); border-color: var(--live); }
  .status.starting { background: var(--warn); border-color: var(--warn); }
  .status.bad { background: var(--dead); border-color: var(--dead); }

  .rname { grid-area: n; font-family: var(--display); font-size: 13px; }
  .rkit { grid-area: k; font-size: 10px; color: var(--ink-faint); }
  .rwhen { grid-area: w; font-size: 10px; color: var(--ink-faint); }

  /* The staleness marker. Muted on purpose: 13 of 15 souls carry one, so a
     loud treatment would make the normal state of the machine look like an
     outage. It reads as a annotation, and the tooltip carries the fix. */
  .rstale { grid-area: g; font-size: 10px; font-variant-numeric: tabular-nums; justify-self: end; }
  .rstale.behind { color: var(--warn); }
  .rstale.unknown { color: var(--ink-faint); }

  /* The row's action. Sits beside the row rather than inside it — a button
     nested in a button is invalid markup and the inner click never arrives.
     Quiet until hovered: most rows on this machine carry one. */
  .repos li { position: relative; }
  .sync {
    position: absolute; right: 0.3rem; bottom: 0.3rem;
    font-size: 9px; line-height: 1; padding: 0.15rem 0.35rem;
    border: 1px solid var(--rule); background: var(--paper);
    color: var(--ink-faint); cursor: pointer;
  }
  .sync:hover:not(:disabled) { border-color: var(--ink); color: var(--ink); }
  .sync.running { color: var(--warn); border-color: var(--warn); cursor: progress; }
  .sync.failed { color: var(--dead); border-color: var(--dead); }
  /* make room so the marker and the button never overlap */
  .repos li:has(.sync) .rstale { margin-right: 2.6rem; }
  .repo.active .rstale { color: var(--ink-soft); }

  .views { display: flex; gap: 0.3rem; }
  .views button { flex: 1; font-size: 11px; padding: 0.2rem 0.3rem; border: 1px solid var(--rule); }
  .views button.on { background: var(--sel); color: var(--sel-ink); border-color: var(--ink-soft); }

  .search {
    width: 100%; font: inherit; font-size: 12px;
    border: 1px solid var(--rule); padding: 0.25rem 0.4rem; background: var(--paper); color: var(--ink);
  }
  .search:focus { outline: 1px solid var(--ink); border-color: var(--ink); }

  .classes { flex: 1; overflow-y: auto; }
  .classes li { display: flex; align-items: center; gap: 0.2rem; }
  .cls {
    flex: 1; display: flex; align-items: center; gap: 0.4rem;
    border: none; background: none; padding: 0.15rem 0.2rem;
    font-size: 11px; text-align: left; min-width: 0;
  }
  .cls:hover { background: var(--paper-tint); color: inherit; }
  .cls.off { opacity: 0.35; }
  .cls.off .swatch { background: transparent !important; border: 1px solid var(--ink-faint); }
  .swatch { width: 9px; height: 9px; flex: none; }
  .tick { width: 9px; flex: none; font-size: 9px; color: var(--ink-soft); }
  .cname { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ccount { color: var(--ink-faint); font-variant-numeric: tabular-nums; }
  .only {
    border: none; background: none; padding: 0 0.2rem;
    font-size: 9px; text-transform: uppercase; color: var(--ink-faint); opacity: 0;
  }
  .classes li:hover .only { opacity: 1; }
  .only:hover { background: none; color: var(--ink); text-decoration: underline; }

  .foot { font-size: 10px; color: var(--ink-faint); margin: 0.35rem 0 0; }
  .foot.none { color: var(--warn); }
</style>
