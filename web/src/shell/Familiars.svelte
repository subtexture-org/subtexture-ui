<script lang="ts">
  // The sidebar every app shares: familiars, then shared stores, each in
  // alphabetical order and grouped by squad. Choosing one here changes it in
  // every app. A row the open app does not hold stays in the list, dimmed,
  // so the list never jumps about as you move between apps.
  import { who, type WhoEntry } from '../shared/who.svelte'

  interface Props {
    /** The app on screen, as syrinx names apps: pan, ravel, git-lex, horae, punctum. Null for system. */
    app: string | null
    onpick: (id: string) => void
  }
  let { app, onpick }: Props = $props()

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
  const has = (e: WhoEntry) => !app || e.apps.includes(app)
</script>

{#snippet list(title: string, gs: ReturnType<typeof groups>)}
  <section>
    <h2>{title} <span class="n">{gs.reduce((n, g) => n + g.rows.length, 0)}</span></h2>
    {#each gs as g (g.org)}
      {#if gs.length > 1}<h3>{g.org}</h3>{/if}
      <ul>
        {#each g.rows as e (e.id)}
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

<aside>
  {#if who.error && !who.entries.length}
    <p class="warn">{who.error}</p>
  {:else if !who.entries.length}
    <p class="dim">asking syrinx…</p>
  {:else}
    {@render list('familiars', familiars)}
    {#if stores.length}{@render list('stores', stores)}{/if}
    {#if who.error}<p class="warn small" title={who.error}>list may be stale</p>{/if}
  {/if}
</aside>

<style>
  aside { height: 100%; overflow-y: auto; padding: 0.6rem 0 1.5rem; border-right: 1px solid var(--rule-strong); background: var(--paper); }
  section + section { margin-top: 1rem; }
  h2 { font-size: 0.66rem; font-weight: normal; text-transform: uppercase; letter-spacing: 0.14em; color: var(--ink-faint); padding: 0 0.8rem 0.3rem; }
  h3 { font-size: 0.62rem; font-weight: normal; color: var(--ink-faint); padding: 0.45rem 0.8rem 0.15rem; font-family: var(--mono); }
  .n { margin-left: 0.3rem; }
  ul { list-style: none; margin: 0; padding: 0; }
  button {
    display: block; width: 100%; text-align: left; border: 0; background: none; border-radius: 0;
    padding: 0.18rem 0.8rem; font-family: var(--display); font-size: 0.92rem; color: var(--ink-soft);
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
