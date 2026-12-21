<script lang="ts">
  // The iris section: the door to the image models, on one page. What iris
  // is, the models loaded on this machine, every server it sends work to and
  // whether it answers, the percept nodes it found, each capability with
  // what it did in the last two hours, and iris's controls when it offers
  // them. Talks only to /api/iris. Asked every 5 seconds while on screen.
  //
  // Controls are shown, not changed: changing one waits for the browser
  // pass the stack agreed for anything that can start rented machines.
  import type { SectionProps } from '../../shared/sections'
  import { getHealth, getControls, type Health, type Controls, type Activity, type Control } from './api'

  let { active }: SectionProps = $props()
  let health = $state<Health | null>(null)
  let controls = $state<Controls | null>(null)
  let error = $state<string | null>(null)
  let asked = $state<Date | null>(null)

  async function load() {
    try {
      const [h, c] = await Promise.all([getHealth(), getControls().catch(() => null)])
      health = h
      controls = c
      error = h.error
    } catch (e) {
      error = (e as Error).message
    }
    asked = new Date()
  }

  $effect(() => {
    if (!active) return
    load()
    const t = setInterval(load, 5000)
    return () => clearInterval(t)
  })

  const iris = $derived(health?.iris ?? null)
  const configured = $derived(new Set(iris?.configuredCapabilities ?? []))
  const local = $derived(iris?.sidecars?.irisd ?? null)
  const servers = $derived(
    Object.entries(iris?.sidecars ?? {})
      .map(([name, s]) => ({ name, ...s, answer: iris?.upstreamLastAnswer?.[name] }))
      .sort((a, b) => a.name.localeCompare(b.name)),
  )
  const nodes = $derived(Object.entries(iris?.percept?.nodes ?? {}).map(([id, n]) => ({ id, ...n })))
  // Every capability iris is set up for, and every kind it was asked for in
  // the last two hours, whether set up or not.
  const kinds = $derived.by(() => {
    const by = iris?.last2h?.byKind ?? {}
    const names = new Set<string>([...configured, ...Object.keys(by)])
    return [...names]
      .map((k) => ({ kind: k, a: by[k] as Activity | undefined, setUp: setUp(k) }))
      .sort((x, y) => total(y.a) - total(x.a) || x.kind.localeCompare(y.kind))
  })

  // A kind is set up when iris names it exactly, or names what it starts
  // with: gen covers every gen/<kind>.
  function setUp(kind: string): boolean {
    return [...configured].some((c) => kind === c || kind.startsWith(c + '/'))
  }
  const busy = $derived(kinds.filter((k) => total(k.a) > 0))
  // A name that only covers other kinds (gen, for gen/ltx) is quiet only
  // when every kind it covers is.
  const idle = $derived(
    kinds.filter((k) => total(k.a) === 0 && !busy.some((b) => b.kind.startsWith(k.kind + '/'))),
  )
  const total = (a?: Activity) => (a?.processed ?? 0) + (a?.failed ?? 0)
  const num = (x?: number) => (x ?? 0).toLocaleString()
  const secs = (ms?: number) => (ms == null ? '' : ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(1)} s`)
  const age = (s?: number) => (s == null ? '' : s < 90 ? `${Math.round(s)}s ago` : `${Math.round(s / 60)}m ago`)

  function where(url?: string): string {
    if (!url) return ''
    try {
      const u = new URL(url)
      return u.hostname === '127.0.0.1' || u.hostname === 'localhost' ? `this machine :${u.port}` : u.host
    } catch {
      return url
    }
  }

  function since(t?: string): string {
    if (!t) return ''
    const s = Math.max(0, (Date.now() - Date.parse(t)) / 1000)
    if (s < 3600) return `${Math.round(s / 60)}m`
    if (s < 48 * 3600) return `${Math.round(s / 3600)}h`
    return `${Math.round(s / 86400)}d`
  }

  function shown(v: unknown, c: Control): string {
    const o = c.options?.find((o) => o.value === v)
    if (o?.label) return o.label
    if (typeof v === 'boolean') return v ? 'on' : 'off'
    return v == null ? '' : String(v)
  }

  const pending = (c: Control) => c.target != null && c.target !== c.value
  // A change that waits for a restart stays "changing" with no time to check
  // back: it waits for a person, so it is drawn as waiting, not as busy.
  const waitsForPerson = (c: Control) => c.state === 'changing' && pending(c) && c.retryAfterMs == null

  function price(c: Control): string {
    const k = c.costs
    if (!k || k.amount == null) return ''
    return `${k.currency ?? ''} ${k.amount}${k.per ? ` / ${k.per}` : ''}`.trim()
  }
</script>

<div class="page">
  <div class="top">
    {#if iris}
      <span class="dot" class:live={iris.ok} class:dead={iris.ok === false}></span>
      <b>iris</b>
      <span>{iris.ok ? 'ok' : 'not ok'}</span>
      {#if iris.version}<span class="meta">v{iris.version}</span>{/if}
      {#if iris.startedAt}<span class="meta">up {since(iris.startedAt)}</span>{/if}
      {#if iris.authMode}<span class="meta" class:enforced={iris.authMode === 'enforced'}>{iris.authMode}</span>{/if}
      <span class="spacer"></span>
      <span class="meta">{health?.url}</span>
    {:else}
      <b>iris</b>
    {/if}
    {#if asked}<span class="meta">read {asked.toLocaleTimeString()}</span>{/if}
  </div>

  <main>
    {#if error && !iris}
      <p class="state bad">{error}</p>
    {:else if !iris}
      <p class="state">Asking iris…</p>
    {:else}
      <div class="grid">
        <section>
          <h2>Models on this machine</h2>
          {#if local}
            <dl>
              <dt>sidecar</dt><dd>{local.up ? 'up' : 'down'}{local.tier ? ` · ${local.tier} tier` : ''}</dd>
              {#each Object.entries(local.models ?? {}) as [role, model]}
                <dt>{role}</dt>
                <dd>
                  <span class="dot" class:live={local.ready?.[role]} class:dead={local.ready?.[role] === false}></span>{model}
                </dd>
              {/each}
              <dt>load at start</dt><dd>{(iris.local_models_load_at_boot ?? local.local_models_load_at_boot) ? 'yes' : 'no'}</dd>
            </dl>
          {:else}
            <p class="empty">No local model sidecar.</p>
          {/if}
        </section>

        <section>
          <h2>Percept nodes</h2>
          {#if !iris.percept}
            <p class="empty">iris does not report percept nodes.</p>
          {:else if nodes.length === 0}
            <p class="empty">None found. Segment, embed and pose run on this machine; depth is not available.</p>
          {:else}
            {#each nodes as n}
              <div class="node">
                <span class="dot" class:live={n.online && n.ready} class:warn={n.online && !n.ready} class:dead={!n.online}></span>
                <span class="host">{where(n.url)}</span>
                <span class="meta">{n.online ? (n.ready ? 'ready' : 'starting') : 'offline'}</span>
                {#if n.error}<div class="err">{n.error}</div>{/if}
              </div>
            {/each}
            {#if iris.percept.age_s != null}<p class="meta">checked {age(iris.percept.age_s)}</p>{/if}
          {/if}
        </section>
      </div>

      <section class="wide">
        <h2>Servers <span class="sub">{servers.filter((s) => s.up).length} of {servers.length} answering</span></h2>
        <table>
          <thead><tr><th></th><th>server</th><th>model</th><th>where</th><th class="num">answers in</th><th>checked</th><th>last answer</th></tr></thead>
          <tbody>
            {#each servers as s}
              <tr class:down={!s.up}>
                <td><span class="dot" class:live={s.up && s.enabled !== false} class:dead={!s.up && s.enabled !== false}></span></td>
                <td class="name">{s.name}{s.enabled === false ? ' (off)' : ''}</td>
                <td class="model">{s.model ?? (s.models ? 'the models above' : '')}{s.backend ? ` · ${s.backend}` : ''}</td>
                <td>{s.provider ? `${s.provider} · ` : ''}{where(s.url)}</td>
                <td class="num">{secs(s.ms)}</td>
                <td class="dim">{age(s.age_s)}</td>
                <td class:err={s.answer && s.answer.ok === false}>
                  {s.answer?.status === 'busy' ? 'in a call' : (s.answer?.status ?? '')}{s.answer?.detail ? ` · ${s.answer.detail}` : ''}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </section>

      <section class="wide">
        <h2>
          Capabilities
          <span class="sub">
            last 2 h: {num(iris.last2h?.processed)} worked, {num(iris.last2h?.failed)} failed{iris.last2h?.p95Ms ? ` · p95 ${secs(iris.last2h.p95Ms)}` : ''}
          </span>
        </h2>
        <table>
          <thead><tr><th>kind</th><th>set up</th><th class="num">worked</th><th class="num">failed</th><th class="num">mean</th></tr></thead>
          <tbody>
            {#each busy as k}
              <tr>
                <td class="name">{k.kind}</td>
                <td class:dim={k.setUp}>{k.setUp ? 'yes' : 'not set up'}</td>
                <td class="num">{k.a ? num(k.a.processed) : ''}</td>
                <td class="num" class:bad={!!k.a?.failed && k.setUp}>{k.a?.failed ? num(k.a.failed) : ''}</td>
                <td class="num dim">{k.a ? secs(k.a.meanMs) : ''}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if idle.length}
          <p class="meta idle">No calls in 2 h: {idle.map((k) => k.kind + (k.setUp ? '' : ' (not set up)')).join(', ')}</p>
        {/if}
      </section>

      <section class="wide">
        <h2>Controls</h2>
        {#if !controls || !controls.offered}
          <p class="empty">This iris does not offer controls yet. They come with its controls list; until then changes go through m3rc or iris's config.</p>
        {:else if controls.error}
          <p class="empty">Could not read iris's controls. {controls.error}</p>
        {:else if controls.controls.length === 0}
          <p class="empty">iris offers no controls.</p>
        {:else}
          <table>
            <thead><tr><th>control</th><th>now</th><th>state</th><th>cost</th><th>change</th></tr></thead>
            <tbody>
              {#each controls.controls as c}
                <tr>
                  <td class="name" title={c.help ?? c.id}>{c.label ?? c.id}</td>
                  <td>
                    {shown(c.value, c)}
                    {#if pending(c)}<span class="pending">→ {shown(c.target, c)}{c.needsRestart ? ' after restart' : ''}</span>{/if}
                  </td>
                  <td class:err={c.state === 'failed'} class:dim={c.state === 'ready'} class:wait={waitsForPerson(c)}>
                    {waitsForPerson(c) ? 'waiting for a restart' : (c.state ?? '')}{c.detail ? ` · ${c.detail}` : ''}
                  </td>
                  <td>{price(c)}</td>
                  <td class="dim" title={c.cannotChangeReason ?? ''}>
                    {#if c.canChange === false}not from here{c.cannotChangeReason ? ` · ${c.cannotChangeReason}` : ''}{:else}{c.needsRestart ? 'takes effect at restart' : ''}{/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
          <p class="meta">Shown only for now. Changing them from here comes with the browser pass.</p>
        {/if}
      </section>

      {#if iris.config_source}<p class="meta foot">config: {iris.config_source}</p>{/if}
    {/if}
  </main>
</div>

<style>
  .page { display: flex; flex-direction: column; height: 100%; }
  .top { display: flex; align-items: baseline; gap: 0.9rem; padding: 0.45rem 0.9rem; border-bottom: 1px solid var(--rule-strong); white-space: nowrap; overflow: hidden; }
  .top b { font-weight: 600; }
  .spacer { flex: 1; }
  .meta { font-size: 0.75rem; color: var(--ink-faint); }
  main { overflow: auto; padding: 1rem 0.9rem 2rem; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(22rem, 1fr)); gap: 1.4rem; }
  section { margin-bottom: 1.6rem; }
  h2 { font-family: var(--mono); font-size: 0.72rem; font-weight: 400; letter-spacing: 0.12em; text-transform: uppercase; color: var(--ink-soft); margin: 0 0 0.5rem; }
  h2 .sub { text-transform: none; letter-spacing: 0; color: var(--ink-faint); margin-left: 0.8rem; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 0.2rem 0.9rem; margin: 0; font-family: var(--mono); font-size: 0.75rem; }
  dt { color: var(--ink-faint); }
  dd { margin: 0; overflow-wrap: anywhere; }
  table { border-collapse: collapse; font-size: 0.82rem; }
  th { text-align: left; font-weight: normal; color: var(--ink-faint); font-size: 0.72rem; padding: 0 0.9rem 0.4rem 0; border-bottom: 1px solid var(--rule); }
  td { padding: 0.35rem 0.9rem 0.35rem 0; border-bottom: 1px solid var(--rule); vertical-align: middle; white-space: nowrap; }
  .num { text-align: right; font-variant-numeric: tabular-nums; }
  .name { font-family: var(--display); }
  tr.down .name { color: var(--ink-faint); }
  .node { margin: 0.25rem 0; font-size: 0.82rem; }
  .host { margin-right: 0.6rem; }
  .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; background: var(--rule-strong); margin-right: 0.35rem; }
  .dot.live { background: var(--live); }
  .dot.warn { background: var(--warn); }
  .dot.dead { background: var(--dead); }
  .enforced { color: var(--live); }
  .bad { color: var(--dead); }
  .err { color: var(--warn); white-space: normal; }
  .dim { color: var(--ink-faint); }
  .empty, .state { color: var(--ink-faint); font-size: 0.82rem; }
  .foot { margin-top: 1rem; }
  .model { font-family: var(--mono); font-size: 0.75rem; }
  .pending { margin-left: 0.4rem; color: var(--warn); }
  .wait { color: var(--warn); }
  .idle { margin-top: 0.5rem; white-space: normal; max-width: 48rem; }
</style>
