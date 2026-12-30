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
  // Iris's routes, always in this order, so a route with no calls in two
  // hours keeps its row (iris leaves it out of byKind) and the lines can be
  // read down the page. A route iris reports that is not listed here is
  // added at the end.
  const ROUTES = [
    'percept/depth', 'percept/pose', 'percept/embed-8b', 'percept/video-embed', 'percept/vlm',
    'percept/segment', 'percept/face', 'percept/dino', 'percept/siglip2', 'percept/iqa',
    'percept/aesthetics', 'percept/ocr', 'gliner2-decide', 'gen/ltx', 'render',
  ]
  // Which entry of iris's sidecars serves a route, where the names make it
  // plain. Depth and pose go to the percept nodes. A route not named here
  // shows no server rather than a guess.
  const SERVED_BY: Record<string, string> = {
    'percept/embed-8b': 'embed8b',
    'percept/vlm': 'vlm.local',
    'percept/segment': 'irisd',
    'percept/face': 'face',
    'percept/dino': 'dino',
    'percept/siglip2': 'siglip2',
    'percept/iqa': 'iqa',
    'percept/ocr': 'apple_vision',
    'gliner2-decide': 'gliner',
  }
  const NODE_ROUTES = new Set(['percept/depth', 'percept/pose'])

  const routes = $derived.by(() => {
    const by = iris?.last2h?.byKind ?? {}
    const extra = Object.keys(by).filter((k) => !ROUTES.includes(k)).sort()
    return [...ROUTES, ...extra].map((k) => ({ kind: k, a: by[k] as Activity | undefined, setUp: setUp(k), at: servedBy(k) }))
  })

  // Where a route's work goes, and whether that answers.
  function servedBy(kind: string): { name: string; where: string; up: boolean | undefined } | null {
    if (NODE_ROUTES.has(kind)) {
      if (!nodes.length) return null
      return { name: 'percept node', where: nodes.map((n) => where(n.url)).join(', '), up: nodes.some((n) => n.online && n.ready) }
    }
    const name = SERVED_BY[kind]
    const sc = name ? iris?.sidecars?.[name] : undefined
    if (!name || !sc) return null
    return { name, where: where(sc.url), up: sc.enabled === false ? undefined : sc.up }
  }

  // A route is set up when iris names it exactly, or names what it starts
  // with: gen covers every gen/<kind>.
  function setUp(kind: string): boolean {
    return [...configured].some((c) => kind === c || kind.startsWith(c + '/'))
  }

  // The window every line shares, from the top-level last2h.
  const span = $derived.by(() => {
    const l = iris?.last2h
    const n = l?.processedBuckets?.length ?? 24
    return { n, secs: l?.bucketSeconds ?? 300, start: l?.bucketStartEpoch ?? null }
  })
  // The scale for the bars: the busiest single bucket of any route, so a
  // tall line means many calls, and lines compare down the page.
  const peak = $derived(
    Math.max(1, ...routes.map((r) => Math.max(0, ...(r.a?.processedBuckets ?? []).map((p, i) => p + (r.a?.failedBuckets?.[i] ?? 0))))),
  )
  const W = 168
  const H = 20
  function bars(a: Activity | undefined) {
    const n = span.n
    const w = W / n
    return Array.from({ length: n }, (_, i) => {
      const p = a?.processedBuckets?.[i] ?? 0
      const f = a?.failedBuckets?.[i] ?? 0
      const t = span.start == null ? '' : new Date((span.start + i * span.secs) * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
      // Any call at all gets at least a sliver, so a lone failure shows.
      const h = (c: number) => (c ? Math.max((c / peak) * H, 2) : 0)
      return { x: i * w, w: Math.max(w - 1, 1), p: h(p), f: h(f), tip: `${t}  ${p} worked${f ? `, ${f} failed` : ''}` }
    })
  }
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
          Endpoints
          <span class="sub">
            last 2 h: {num(iris.last2h?.processed)} worked, {num(iris.last2h?.failed)} failed{iris.last2h?.p95Ms ? ` · p95 ${secs(iris.last2h.p95Ms)}` : ''}
          </span>
        </h2>
        <table>
          <thead>
            <tr><th>route</th><th>served by</th><th>calls every {Math.round(span.secs / 60)} min, 2 h</th><th class="num">worked</th><th class="num">failed</th><th class="num">mean</th></tr>
          </thead>
          <tbody>
            {#each routes as r (r.kind)}
              <tr class:quiet={!r.a}>
                <td class="name">{r.kind}{#if !r.setUp}<span class="dim"> · not set up</span>{/if}</td>
                <td>
                  {#if r.at}
                    <span class="dot" class:live={r.at.up === true} class:dead={r.at.up === false}></span>{r.at.name}<span class="dim"> · {r.at.where}</span>
                  {/if}
                </td>
                <td>
                  <svg class="spark" viewBox="0 0 {W} {H}" width={W} height={H} aria-label="{r.kind}: calls in each five minutes of the last two hours">
                    <line x1="0" y1={H - 0.5} x2={W} y2={H - 0.5} class="base" />
                    {#each bars(r.a) as b}
                      <rect x={b.x} y={0} width={b.w} height={H} class="hit"><title>{b.tip}</title></rect>
                      <rect x={b.x} y={H - b.p - b.f} width={b.w} height={b.p} class="p" />
                      <rect x={b.x} y={H - b.f} width={b.w} height={b.f} class="f" />
                    {/each}
                  </svg>
                </td>
                <td class="num">{r.a ? num(r.a.processed) : ''}</td>
                <td class="num" class:bad={!!r.a?.failed}>{r.a?.failed ? num(r.a.failed) : ''}</td>
                <td class="num dim">{r.a ? secs(r.a.meanMs) : ''}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p class="meta idle">Grey is calls that worked, red calls that failed, oldest on the left; every line uses the same scale, so heights compare down the page. Hover a bar for its time and counts. A flat line is a route with no calls in two hours.</p>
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
  tr.quiet .name { color: var(--ink-faint); }
  .spark { display: block; }
  .spark .base { stroke: var(--rule); stroke-width: 1; }
  .spark .hit { fill: transparent; }
  .spark .hit:hover { fill: var(--paper-tint); }
  .spark .p { fill: var(--ink-soft); pointer-events: none; }
  .spark .f { fill: var(--dead); pointer-events: none; }
</style>
