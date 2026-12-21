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
  import HoraeSection from './sections/horae/HoraeSection.svelte'
  import IrisSection from './sections/iris/IrisSection.svelte'
  import PunctumSection from './sections/punctum/PunctumSection.svelte'
  import SystemSection from './sections/system/SystemSection.svelte'
  import { hashSection, rememberHash, showSection, type SectionId } from './shared/hash'
  import type { Sections } from './shared/sections'
  import { who, whoFromHash, loadWho } from './shared/who.svelte'

  const ORDER: { id: SectionId; title: string; daemon: string }[] = [
    { id: 'pan', title: 'Pan', daemon: 'pand' },
    { id: 'ravel', title: 'ravel', daemon: 'raveld' },
    { id: 'gitlex', title: 'git-lex', daemon: 'gitlexd' },
    { id: 'horae', title: 'horae', daemon: 'horaed' },
    { id: 'punctum', title: 'punctum', daemon: 'punctumd' },
    { id: 'iris', title: 'iris', daemon: 'iris' },
    { id: 'system', title: 'system', daemon: 'subtexture-ui' },
  ]

  let health = $state<Sections | null>(null)
  let healthError = $state<string | null>(null)
  let active = $state<SectionId | null>(null)
  let opened = $state<Record<SectionId, boolean>>({ pan: false, ravel: false, gitlex: false, horae: false, iris: false, punctum: false, system: false })

  // System reads every daemon itself, so it is on whenever this server is.
  const up = (id: SectionId) => (id === 'system' ? !!health : !!health?.[id]?.up)

  function open(id: SectionId) {
    if (!up(id) && !opened[id]) {
      // Off, and never opened: show why, without mounting it.
      active = id
      showSection(id, who.id)
      return
    }
    active = id
    opened[id] = true
    showSection(id, who.id)
  }

  // A familiar or store chosen in any app's list: every app follows it. The
  // address moves to it now for the app on screen; the others when next opened.
  $effect(() => {
    const id = who.id
    if (id && active) showSection(active, id)
  })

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
    who.id = whoFromHash()
    ;(async () => {
      await Promise.all([poll(), loadWho()])
      // Nobody named in the address: the first familiar, alphabetically.
      if (!who.id) who.id = who.entries.filter((e) => e.kind === 'familiar').map((e) => e.id).sort()[0] ?? null
      const want = hashSection()
      open(want ?? ORDER.find((x) => up(x.id))?.id ?? 'pan')
    })()
    const iv = setInterval(poll, 10000)
    const wv = setInterval(loadWho, 60000)
    return () => (clearInterval(iv), clearInterval(wv))
  })

  // A section that was off when chosen comes on by itself once its daemon
  // answers.
  $effect(() => {
    if (active && !opened[active] && up(active)) opened[active] = true
  })

  $effect(() => {
    const t = ORDER.find((x) => x.id === active)?.title
    const w = who.id?.split('/')[1]
    document.title = [w, t, 'subtexture'].filter(Boolean).join(' · ')
  })
</script>

<div class="shell">
  <header class="stbar">
    <span class="brand">subtexture</span>
    <nav class="apps" aria-label="apps">
      {#each ORDER as s (s.id)}
        <button
          class:on={active === s.id}
          class:off={health && !up(s.id)}
          onclick={() => open(s.id)}
          title={s.id === 'system' ? 'every daemon, from its /health' : health && !up(s.id) ? `${s.daemon} is not answering at ${health[s.id].url}` : `${s.daemon} at ${health?.[s.id]?.url ?? '…'}`}
        >{s.title}</button>
      {/each}
    </nav>
    {#if who.id}<span class="who" title={who.id}>{who.id.split('/')[1]}</span>{/if}
  </header>

  <div class="space">
    {#if opened.pan}
      <div class="sec" class:hidden={active !== 'pan'}><PanSection active={active === 'pan'} /></div>
    {/if}
    {#if opened.ravel}
      <div class="sec" class:hidden={active !== 'ravel'}><RavelSection active={active === 'ravel'} /></div>
    {/if}
    {#if opened.gitlex}
      <div class="sec" class:hidden={active !== 'gitlex'}><GitlexSection active={active === 'gitlex'} /></div>
    {/if}
    {#if opened.horae}
      <div class="sec" class:hidden={active !== 'horae'}><HoraeSection active={active === 'horae'} /></div>
    {/if}
    {#if opened.iris}
      <div class="sec" class:hidden={active !== 'iris'}><IrisSection active={active === 'iris'} /></div>
    {/if}
    {#if opened.punctum}
      <div class="sec" class:hidden={active !== 'punctum'}><PunctumSection active={active === 'punctum'} /></div>
    {/if}
    {#if opened.system}
      <div class="sec" class:hidden={active !== 'system'}><SystemSection active={active === 'system'} /></div>
    {/if}

    {#if active && !opened[active]}
      {@const s = ORDER.find((x) => x.id === active)!}
      <div class="why">
        {#if !health}
          <p>{healthError ? `subtexture-ui's own server is not answering: ${healthError}` : 'asking the daemons…'}</p>
        {:else if s.id !== 'system'}
          {@const d = health[s.id]}
          <h2>{s.title} is switched off</h2>
          <p><code>{s.daemon}</code> is not answering at <code>{d.url}</code>.</p>
          {#if d.error}<p class="err">{d.error}</p>{/if}
          <p class="dim">The app switches on by itself once {s.daemon} answers; this page asks every 10 seconds.</p>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  /* The subtexture bar across the top, the familiars down the left, and
     the application space: each app draws its own bar and panels in it. */
  .shell { display: grid; grid-template-rows: auto 1fr; height: 100vh; }
  .stbar { display: flex; align-items: center; gap: 1rem; padding: 0.4rem 0.9rem; border-bottom: 1px solid var(--rule-strong); background: var(--paper); }
  .brand { font-family: var(--display); font-size: 1.05rem; letter-spacing: 0.04em; }
  .who { margin-left: auto; font-family: var(--display); font-size: 1.05rem; color: var(--sel-ink); }
  nav.apps { display: flex; gap: 0.35rem; padding-left: 1rem; border-left: 1px solid var(--rule-strong); }
  nav.apps button { font-family: var(--display); font-size: 0.88rem; padding: 0.15rem 0.75rem; color: var(--ink-soft); background: none; border: 1px solid var(--rule-strong); border-radius: 3px; }
  nav.apps button:hover { color: var(--ink); border-color: var(--ink-faint); }
  nav.apps button.on { color: var(--sel-ink); background: var(--sel); border-color: var(--ink-soft); }
  nav.apps button.off { text-decoration: line-through; color: var(--rule-strong); }
  .space { min-width: 0; min-height: 0; position: relative; }
  .sec { height: 100%; }
  .sec.hidden { display: none; }
  .why { padding: 3rem 2rem; max-width: 46rem; }
  .why h2 { margin-bottom: 1rem; }
  .why p { margin: 0.5rem 0; }
  .err { color: var(--warn); white-space: pre-wrap; }
  .dim { color: var(--ink-faint); font-size: 0.85rem; }
</style>
