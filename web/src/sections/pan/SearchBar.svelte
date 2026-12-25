<script lang="ts">
  // Search the open store, or the open set, by words or by an image (L on
  // the image under the cursor). Pan's vector search answers nearest
  // first; the grid then shows the hits like a set, so every mark works on
  // them as it does anywhere.
  import type { SearchQuery } from './api'
  import { count } from './format'

  interface Props {
    query: SearchQuery | null
    /** The set the search is held to, if any. */
    set: string | null
    found: number | null
    unlisted: number
    busy: boolean
    onsearch: (q: SearchQuery) => void
    onclear: () => void
  }
  let { query, set, found, unlisted, busy, onsearch, onclear }: Props = $props()

  let words = $state('')
  let input: HTMLInputElement | undefined = $state()

  // A text search shows its words; any other search empties the box.
  $effect(() => {
    words = query && 'text' in query ? query.text : ''
  })

  function submit(e: Event) {
    e.preventDefault()
    const t = words.trim()
    if (t) onsearch({ text: t })
    else if (query) onclear()
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault()
      if (query) onclear()
      input?.blur()
    }
  }

  // / puts the cursor in the box from anywhere in the section.
  function onwindowkey(e: KeyboardEvent) {
    const t = e.target as HTMLElement
    if (t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA') return
    if (e.key === '/' && !e.metaKey && !e.ctrlKey && !e.altKey && input?.offsetParent) {
      e.preventDefault()
      input.focus()
      input.select()
    }
  }
</script>

<svelte:window onkeydown={onwindowkey} />

<form class="bar" onsubmit={submit}>
  <input
    bind:this={input}
    bind:value={words}
    onkeydown={onkey}
    type="search"
    placeholder={set ? `search the set ${set}` : 'search this store'}
    title="words, then Enter. / to come here, Esc to clear. L on an image: more like it"
    aria-label="search"
  />
  {#if busy}
    <span class="n">searching…</span>
  {:else if query}
    <span class="what">{'like' in query ? `more like ${query.like}` : 'nearest first'}</span>
    {#if found !== null}<span class="n">{count(found)} found{unlisted ? ` · ${count(unlisted)} not listed yet` : ''}</span>{/if}
    <button type="button" class="clear" onclick={onclear} title="back to the set (Esc in the box)">clear</button>
  {/if}
</form>

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.3rem 0.7rem;
    background: var(--paper);
    border-bottom: 1px solid var(--rule);
    font-size: 0.72rem;
    white-space: nowrap;
  }
  input {
    flex: 0 1 26rem;
    min-width: 8rem;
    font: inherit;
    padding: 0.15rem 0.45rem;
    border: 1px solid var(--rule-strong);
    background: var(--paper);
    color: var(--ink);
  }
  input:focus { outline: 1px solid var(--ink-soft); }
  .what { color: var(--ink-soft); }
  .n { color: var(--ink-faint); }
  .clear { border: 0; background: none; text-decoration: underline; color: var(--ink-soft); font-size: 0.72rem; padding: 0; }
</style>
