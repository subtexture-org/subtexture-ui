<script lang="ts" module>
  // Folded or open: one setting for every app's copy of the list, kept
  // across reloads. Folded, only the row on screen shows.
  const KEY = 'subtexture.familiars.folded'
  function readFolded(): boolean {
    try {
      return localStorage.getItem(KEY) === '1'
    } catch {
      return false
    }
  }
  const fold = $state({ folded: readFolded() })
  function toggleFold() {
    fold.folded = !fold.folded
    try {
      localStorage.setItem(KEY, fold.folded ? '1' : '0')
    } catch {}
  }
</script>

<script lang="ts">
  // The list of familiars, then shared stores, each in alphabetical order
  // and grouped by squad, drawn at the top of every app's left rail. Choosing
  // one here changes it in every app. A row this app does not hold stays in
  // the list, dimmed, so the list is the same wherever you are.
  import { who, type WhoEntry } from './who.svelte'

  interface Props {
    /** This app, as syrinx names apps: pan, ravel, git-lex, horae, punctum. */
    app: string
  }
  let { app }: Props = $props()
  const onpick = (id: string) => (who.id = id)

  function groups(kind: WhoEntry['kind']) {
    const by = new Map<string, WhoEntry[]>()
    for (const e of who.entries.filter((e) => e.kind === kind)) {
      if (!by.has(e.org)) by.set(e.org, [])
      by.get(e.org)!.push(e)
    }
    const cmp = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true })
    return [...by.entries()]
      .sort(([a], [b]) => cmp(a, b))
      .map(([org, rows]) => ({ org, rows: rows.sort((a, b) => cmp(a.store, b.store)) }))
  }
  const familiars = $derived(groups('familiar'))
  const stores = $derived(groups('store'))
  const has = (e: WhoEntry) => e.apps.includes(app)

  // Each app has its own copy of this list, so keep the chosen row in view
  // in each: a choice made in one app is not scrolled off in the next.
  let box: HTMLDivElement | undefined = $state()
  $effect(() => {
    void who.id
    void who.entries.length
    queueMicrotask(() => box?.querySelector('button.on')?.scrollIntoView({ block: 'nearest' }))
  })
</script>

{#snippet list(title: string, gs: ReturnType<typeof groups>, first: boolean)}
  <section>
    <h2>
      {#if first}<button class="fold" onclick={toggleFold} title="{fold.folded ? 'show' : 'fold'} the list (every app)">{fold.folded ? '▸' : '▾'}</button>{/if}
      {title} <span class="n">{gs.reduce((n, g) => n + g.rows.length, 0)}</span>
    </h2>
    {#each gs as g (g.org)}
      {@const rows = fold.folded ? g.rows.filter((e) => e.id === who.id) : g.rows}
      {#if gs.length > 1 && rows.length}<h3>{g.org}</h3>{/if}
      <ul>
        {#each rows as e (e.id)}
          <li>
            <button
              class:on={who.id === e.id}
              class:absent={!has(e)}
              onclick={() => onpick(e.id)}
              title="{e.id} · {e.apps.join(', ')}{has(e) ? '' : ` · has no ${app} store`}"
            >{e.store}</button>
          </li>
        {/each}
      </ul>
    {/each}
  </section>
{/snippet}

<div class="familiars" bind:this={box}>
  {#if who.error && !who.entries.length}
    <p class="warn">{who.error}</p>
  {:else if !who.entries.length}
    <p class="dim">asking syrinx…</p>
  {:else}
    {@render list('familiars', familiars, true)}
    {#if stores.length && (!fold.folded || stores.some((g) => g.rows.some((e) => e.id === who.id)))}{@render list('stores', stores, false)}{/if}
    {#if who.error}<p class="warn small" title={who.error}>list may be stale</p>{/if}
  {/if}
</div>

<style>
  /* Its own scroll, so a long list never pushes the app's panels off the rail. */
  .familiars { max-height: 38vh; overflow-y: auto; padding: 0.5rem 0 0.6rem; border-bottom: 1px solid var(--rule-strong); flex-shrink: 0; }
  section + section { margin-top: 1rem; }
  h2 { font-size: 0.66rem; font-weight: normal; text-transform: uppercase; letter-spacing: 0.14em; color: var(--ink-faint); padding: 0 0.8rem 0.3rem; }
  h3 { font-size: 0.62rem; font-weight: normal; color: var(--ink-faint); padding: 0.45rem 0.8rem 0.15rem; font-family: var(--mono); }
  .n { margin-left: 0.3rem; }
  h2 .fold {
    display: inline; width: auto; padding: 0 0.35rem 0 0; font-family: var(--mono); font-size: 0.66rem;
    color: var(--ink-faint); background: none;
  }
  h2 .fold:hover { color: var(--ink); background: none; }
  ul { list-style: none; margin: 0; padding: 0; }
  button {
    display: block; width: 100%; text-align: left; border: 0; background: none; border-radius: 0;
    padding: 0.1rem 0.8rem; font-family: var(--display); font-size: 0.88rem; color: var(--ink-soft);
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  button:hover { color: var(--ink); background: var(--paper-tint); }
  button.on { background: var(--sel); color: var(--sel-ink); box-shadow: inset 3px 0 0 var(--live); }
  button.absent { color: var(--rule-strong); }
  button.absent.on { color: var(--ink-faint); }
  .warn { color: var(--warn); padding: 0 0.8rem; font-size: 0.8rem; }
  .small { font-size: 0.7rem; margin-top: 1rem; }
  .dim { color: var(--ink-faint); padding: 0 0.8rem; font-size: 0.8rem; }
</style>
