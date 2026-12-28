<script lang="ts">
  // The left side in the everyone view: from when, and whose. Every store's
  // pictures come in one timeline; a store can be left out (an export holds
  // copies of pictures already in their own stores, so it would show them
  // twice).
  import { count } from './format'

  interface Props {
    /** Each store with how many of its pictures fall between `since` and `until`. */
    stores: { id: string; n: number }[]
    hidden: string[]
    waiting: string[]
    /** The datetime-local value, local time; empty is from the start. */
    since: string
    /** The datetime-local value, local time; empty is up to now. A fixed end
     *  freezes the range while new renders keep arriving. */
    until: string
    onsince: (v: string) => void
    onuntil: (v: string) => void
    ontoggle: (store: string) => void
  }
  let { stores, hidden, waiting, since, until, onsince, onuntil, ontoggle }: Props = $props()

  /** Now, as a datetime-local value in local time. */
  function nowLocal(): string {
    const d = new Date()
    const p = (n: number) => String(n).padStart(2, '0')
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`
  }
</script>

<aside class="rail">
  <h2>everyone</h2>
  <p class="note">Every store's pictures in one timeline, newest first. Marks save to each picture's own store.</p>

  <label class="since">
    <span>made from</span>
    <input type="datetime-local" value={since} onchange={(e) => onsince(e.currentTarget.value)} />
  </label>
  {#if since}<button class="clear" onclick={() => onsince('')}>from the start</button>{/if}

  <label class="since until">
    <span>made until</span>
    <input type="datetime-local" value={until} onchange={(e) => onuntil(e.currentTarget.value)} />
  </label>
  {#if until}
    <button class="clear" onclick={() => onuntil('')}>up to now</button>
  {:else}
    <button class="clear" onclick={() => onuntil(nowLocal())}>freeze at now</button>
  {/if}

  <h2>stores</h2>
  <ul>
    {#each stores as s (s.id)}
      <li>
        <label class:off={hidden.includes(s.id)} title={s.id}>
          <input type="checkbox" checked={!hidden.includes(s.id)} onchange={() => ontoggle(s.id)} />
          <span class="name">{s.id}</span>
          <span class="n">{count(s.n)}</span>
        </label>
      </li>
    {/each}
  </ul>
  {#if waiting.length}
    <p class="note">still reading {waiting.length === 1 ? waiting[0] : `${waiting.length} stores`}…</p>
  {/if}
</aside>

<style>
  .rail { padding: 0.6rem 0.9rem; overflow-y: auto; height: 100%; font-size: 0.8rem; }
  h2 { font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em; color: var(--ink-faint); margin: 0.8rem 0 0.35rem; font-weight: normal; }
  h2:first-child { margin-top: 0; }
  .note { color: var(--ink-faint); margin: 0.2rem 0 0.5rem; line-height: 1.4; }
  .since { display: flex; flex-direction: column; gap: 0.25rem; }
  .since span { color: var(--ink-faint); }
  .since input { font: inherit; }
  .until { margin-top: 0.6rem; }
  .clear { margin-top: 0.3rem; border: 0; padding: 0; background: none; text-decoration: underline; font-size: 0.72rem; }
  ul { list-style: none; margin: 0; padding: 0; }
  li label { display: flex; align-items: center; gap: 0.4rem; padding: 0.15rem 0; cursor: pointer; }
  .name { flex: 1; overflow-wrap: anywhere; }
  .n { color: var(--ink-faint); font-variant-numeric: tabular-nums; }
  .off .name, .off .n { color: var(--ink-faint); text-decoration: line-through; }
</style>
