<script lang="ts">
  // The shell: which section is on screen, and whether each section's daemon
  // answers. A section is mounted the first time it is opened and kept
  // mounted after, hidden, so coming back to it finds it as it was. A
  // section whose daemon does not answer is switched off and says which
  // address it tried; someone with only Pan installed has a Pan app.
  import { onMount } from 'svelte'
  import PanSection from './sections/pan/PanSection.svelte'
  import RavelSection from './sections/ravel/RavelSection.svelte'
  import GitlexSection from './sections/gitlex/GitlexSection.svelte'
  import SystemSection from './sections/system/SystemSection.svelte'
  import { hashSection, rememberHash, showSection, type SectionId } from './shared/hash'
  import type { Sections } from './shared/sections'

  const ORDER: { id: SectionId; title: string; daemon: string }[] = [
    { id: 'pan', title: 'Pan', daemon: 'pand' },
    { id: 'ravel', title: 'ravel', daemon: 'raveld' },
    { id: 'gitlex', title: 'git-lex', daemon: 'gitlexd' },
    { id: 'system', title: 'system', daemon: 'subtexture-ui' },
  ]

  let health = $state<Sections | null>(null)
  let healthError = $state<string | null>(null)
  let active = $state<SectionId | null>(null)
  let opened = $state<Record<SectionId, boolean>>({ pan: false, ravel: false, gitlex: false, system: false })

  // System reads every daemon itself, so it is on whenever this server is.
  const up = (id: SectionId) => (id === 'system' ? !!health : !!health?.[id]?.up)

  function open(id: SectionId) {
    if (!up(id) && !opened[id]) {
      // Off, and never opened: show why, without mounting it.
      active = id
      showSection(id)
      return
    }
    active = id
    opened[id] = true
    showSection(id)
  }

  async function poll() {
    try {
      const r = await fetch('/api/sections')
      if (!r.ok) throw new Error(await r.text())
      health = await r.json()
      healthError = null
    } catch (e) {
      healthError = (e as Error).message
    }
  }

  onMount(() => {
    rememberHash()
    ;(async () => {
      await poll()
      const want = hashSection()
      open(want ?? ORDER.find((x) => up(x.id))?.id ?? 'pan')
    })()
    const iv = setInterval(poll, 10000)
    return () => clearInterval(iv)
  })

  // A section that was off when chosen comes on by itself once its daemon
  // answers.
  $effect(() => {
    if (active && !opened[active] && up(active)) opened[active] = true
  })

  $effect(() => {
    const t = ORDER.find((x) => x.id === active)?.title
    document.title = t ? `${t} · subtexture` : 'subtexture'
  })
</script>

{#snippet nav()}
  <nav class="sections" aria-label="sections">
    {#each ORDER as s, k (s.id)}
      {#if k}<span class="sep">|</span>{/if}
      <button
        class:on={active === s.id}
        class:off={health && !up(s.id)}
        onclick={() => open(s.id)}
        title={s.id === 'system' ? 'every daemon, from its /health' : health && !up(s.id) ? `${s.daemon} is not answering at ${health[s.id].url}` : `${s.daemon} at ${health?.[s.id]?.url ?? '…'}`}
      >{s.title}</button>
    {/each}
  </nav>
{/snippet}

{#if opened.pan}
  <div class="sec" class:hidden={active !== 'pan'}><PanSection active={active === 'pan'} {nav} /></div>
{/if}
{#if opened.ravel}
  <div class="sec" class:hidden={active !== 'ravel'}><RavelSection active={active === 'ravel'} {nav} /></div>
{/if}
{#if opened.gitlex}
  <div class="sec" class:hidden={active !== 'gitlex'}><GitlexSection active={active === 'gitlex'} {nav} /></div>
{/if}

{#if opened.system}
  <div class="sec" class:hidden={active !== 'system'}><SystemSection active={active === 'system'} {nav} /></div>
{/if}

{#if active && !opened[active]}
  {@const s = ORDER.find((x) => x.id === active)!}
  <div class="off-page">
    <header class="top"><span class="brand">subtexture</span>{@render nav()}</header>
    <div class="why">
      {#if !health}
        <p>{healthError ? `subtexture-ui's own server is not answering: ${healthError}` : 'asking the daemons…'}</p>
      {:else if s.id !== 'system'}
        {@const d = health[s.id]}
        <h2>{s.title} is switched off</h2>
        <p><code>{s.daemon}</code> is not answering at <code>{d.url}</code>.</p>
        {#if d.error}<p class="err">{d.error}</p>{/if}
        <p class="dim">The section switches on by itself once {s.daemon} answers; this page asks every 10 seconds.</p>
      {/if}
    </div>
  </div>
{/if}

<style>
  .sec.hidden { display: none; }
  nav.sections { display: flex; gap: 0.35rem; align-items: baseline; margin-left: auto; white-space: nowrap; }
  nav.sections button { border: 0; background: none; padding: 0; font-family: var(--display); font-size: 0.95rem; color: var(--ink-faint); }
  nav.sections button:hover:not(:disabled) { background: none; color: var(--ink); }
  nav.sections button.on { color: var(--ink); text-decoration: underline; text-underline-offset: 4px; }
  nav.sections button.off { text-decoration: line-through; color: var(--rule); }
  nav.sections button.off.on { color: var(--ink-faint); }
  .sep { color: var(--rule); }
  .off-page { height: 100vh; display: flex; flex-direction: column; }
  .top { display: flex; align-items: baseline; gap: 0.9rem; padding: 0.45rem 0.9rem; border-bottom: 1px solid var(--rule-strong); }
  .brand { font-family: var(--display); font-size: 1.05rem; }
  .why { padding: 3rem 2rem; max-width: 46rem; }
  .why h2 { margin-bottom: 1rem; }
  .why p { margin: 0.5rem 0; }
  .err { color: var(--warn); white-space: pre-wrap; }
  .dim { color: var(--ink-faint); font-size: 0.85rem; }
</style>
