<script lang="ts">
  // The machines that can run one of several servers (Arke's
  // machine.<name>.use), and the switch for each. A switch waits for the
  // work in hand, stops the old server and starts the new one, which can
  // take minutes; Arke answers 202 meanwhile, and this reads the list again
  // until the entry is ready or failed.
  import { onMount } from 'svelte'

  interface Option {
    value: string
    label: string
    disabled?: boolean
    reason?: string | null
    confirm?: string | null
  }
  interface Machine {
    id: string
    label: string
    help?: string
    value: string
    target: string | null
    options: Option[]
    state: 'ready' | 'changing' | 'failed' | 'unavailable'
    detail: string | null
    retryAfterMs: number | null
    canChange: boolean
    cannotChangeReason: string | null
    confirm: string | null
    changedAt: string | null
    version: string
  }

  let { active }: { active: boolean } = $props()
  let machines = $state<Machine[]>([])
  let error = $state<string | null>(null)
  // A switch picked and waiting for the person to confirm it.
  let asking = $state<{ m: Machine; o: Option } | null>(null)
  let sending = $state<string | null>(null)
  let refused = $state<Record<string, string>>({})
  let timer: ReturnType<typeof setTimeout> | null = null

  async function load() {
    try {
      const r = await fetch('/api/arke/machines')
      const body = await r.json()
      machines = body.machines ?? []
      error = body.error
    } catch (e) {
      error = (e as Error).message
    }
    schedule()
  }

  // Every 10 s, or as soon as Arke asks while a switch is running.
  function schedule() {
    if (timer) clearTimeout(timer)
    const running = machines.find((m) => m.state === 'changing')
    const wait = running ? Math.min(Math.max(running.retryAfterMs ?? 2000, 1000), 5000) : 10000
    timer = setTimeout(() => {
      if (active || running) load()
      else schedule()
    }, wait)
  }

  onMount(() => {
    load()
    return () => timer && clearTimeout(timer)
  })

  function pick(m: Machine, value: string) {
    const o = m.options.find((x) => x.value === value)
    if (!o || value === m.value) return
    const text = o.confirm ?? m.confirm
    if (text) asking = { m, o }
    else send(m, o)
  }

  async function send(m: Machine, o: Option) {
    asking = null
    sending = m.id
    delete refused[m.id]
    try {
      const r = await fetch(`/api/arke/controls/${encodeURIComponent(m.id)}`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ value: o.value, version: m.version }),
      })
      const body = await r.json().catch(() => ({}))
      if (r.status === 409) refused[m.id] = 'It was changed somewhere else first. This is how it stands now; pick again if you still want to switch.'
      else if (!r.ok) refused[m.id] = body.detail ?? body.error ?? `Arke answered ${r.status}`
      else machines = machines.map((x) => (x.id === body.id ? body : x))
    } catch (e) {
      refused[m.id] = (e as Error).message
    }
    sending = null
    load()
  }

  const label = (m: Machine, v: string | null) => m.options.find((o) => o.value === v)?.label ?? v ?? '—'
</script>

{#if machines.length || error}
  <section class="machines">
    <h2>Machines</h2>
    {#if error}<p class="err">{error}</p>{/if}
    {#each machines as m (m.id)}
      <div class="machine">
        <div class="row">
          <span class="dot" class:live={m.state === 'ready'} class:warn={m.state === 'changing'} class:dead={m.state === 'failed' || m.state === 'unavailable'}></span>
          <span class="name" title={m.help ?? ''}>{m.label}</span>
          <select
            value={m.state === 'changing' ? m.target : m.value}
            disabled={!m.canChange || m.state === 'changing' || sending === m.id}
            onchange={(e) => {
              const sel = e.currentTarget
              const v = sel.value
              sel.value = m.value
              pick(m, v)
            }}
          >
            {#each m.options as o (o.value)}
              <option value={o.value} disabled={o.disabled} title={o.reason ?? ''}>{o.label}{o.disabled && o.reason ? ` (${o.reason})` : ''}</option>
            {/each}
          </select>
        </div>
        <div class="state">
          {#if sending === m.id}
            sending the switch to Arke…
          {:else if m.state === 'changing'}
            switching to {label(m, m.target)}{m.detail ? `: ${m.detail}` : '…'}
          {:else if m.state === 'failed'}
            <span class="err">the switch failed{m.detail ? `: ${m.detail}` : ''}</span>
          {:else}
            {m.detail ?? m.state}
          {/if}
          {#if m.changedAt && m.state !== 'changing'}<span class="dim"> · changed {new Date(m.changedAt).toLocaleString()}</span>{/if}
        </div>
        {#if !m.canChange}<div class="dim">You can see this but not change it: {m.cannotChangeReason ?? 'Arke did not say why'}</div>{/if}
        {#if refused[m.id]}<div class="err">Not switched: {refused[m.id]}</div>{/if}
        {#if asking && asking.m.id === m.id}
          {@const a = asking}
          <div class="confirm">
            <p>Switch {m.label} to <b>{a.o.label}</b>?</p>
            <p>{a.o.confirm ?? m.confirm}</p>
            <p class="dim">It can take a few minutes: Arke lets the work in hand finish, stops the old server, starts the new one and waits for it to answer.</p>
            <button onclick={() => send(a.m, a.o)}>Switch</button>
            <button class="quiet" onclick={() => (asking = null)}>Cancel</button>
          </div>
        {/if}
      </div>
    {/each}
  </section>
{/if}

<style>
  .machines { margin-bottom: 1.6rem; max-width: 46rem; }
  h2 { font-family: var(--display); font-weight: normal; font-size: 0.9rem; margin: 0 0 0.5rem; }
  .machine { padding: 0.5rem 0; border-bottom: 1px solid var(--rule); font-size: 0.82rem; }
  .row { display: flex; align-items: center; gap: 0.6rem; }
  .name { font-family: var(--display); min-width: 9rem; }
  select { font: inherit; font-size: 0.8rem; padding: 0.15rem 0.3rem; background: var(--paper); color: var(--ink); border: 1px solid var(--rule-strong); }
  .state { margin: 0.3rem 0 0 1.2rem; color: var(--ink-soft); }
  .machine > .dim, .machine > .err { margin: 0.25rem 0 0 1.2rem; }
  .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; background: var(--rule-strong); }
  .dot.live { background: var(--live); }
  .dot.warn { background: var(--warn); }
  .dot.dead { background: var(--dead); }
  .err { color: var(--warn); }
  .dim { color: var(--ink-faint); }
  .confirm { margin: 0.5rem 0 0 1.2rem; padding: 0.6rem 0.8rem; border: 1px solid var(--warn); background: var(--paper-tint); }
  .confirm p { margin: 0 0 0.45rem; }
  button { font: inherit; font-size: 0.8rem; padding: 0.2rem 0.8rem; margin-right: 0.5rem; border: 1px solid var(--ink); background: var(--ink); color: var(--paper); cursor: pointer; }
  button.quiet { background: none; color: var(--ink); border-color: var(--rule-strong); }
</style>
