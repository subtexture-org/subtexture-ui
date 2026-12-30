<script lang="ts">
  // The System section: every daemon on one page, from each one's /health.
  // A row per daemon: whether it answers, version, auth mode, uptime, the
  // last two hours as 24 five-minute bars, and any upstream whose last answer
  // was a failure. Asked every 10 seconds while the section is on screen.
  import { onMount } from 'svelte'
  import type { SectionProps } from '../../shared/sections'
  import Machines from './Machines.svelte'

  interface Activity {
    worked: number
    failed: number
    total: number
    p95_ms: number | null
    mean_ms: number | null
    worked_buckets: number[]
    failed_buckets: number[]
    bucket_seconds: number | null
  }
  interface Row {
    name: string
    what: string
    url: string
    up: boolean
    ms: number | null
    error: string | null
    version: string | null
    auth_mode: string | null
    uptime_secs: number | null
    started_at: string | null
    last2h: Activity | null
    kinds: { kind: string; activity: Activity; not_set_up: boolean }[]
    upstream: { name: string; ok: boolean | null; at: string | null; detail: string | null; status: string | null }[]
    ok: boolean | null
    trouble: string[]
    writer: string | null
  }

  let { active }: SectionProps = $props()
  let rows = $state<Row[] | null>(null)
  let error = $state<string | null>(null)
  let asked = $state<Date | null>(null)
  let open = $state<Record<string, boolean>>({})

  async function load() {
    try {
      const r = await fetch('/api/system')
      if (!r.ok) throw new Error(await r.text())
      rows = await r.json()
      error = null
      asked = new Date()
    } catch (e) {
      error = (e as Error).message
    }
  }

  onMount(() => {
    load()
    const iv = setInterval(() => active && load(), 10000)
    return () => clearInterval(iv)
  })

  $effect(() => {
    if (active) load()
  })

  function since(r: Row): string {
    let s = r.uptime_secs
    if (s == null && r.started_at) {
      const t = Date.parse(r.started_at)
      if (!isNaN(t)) s = Math.max(0, Math.round((Date.now() - t) / 1000))
    }
    if (s == null) return '—'
    if (s < 3600) return `${Math.round(s / 60)}m`
    if (s < 86400) return `${(s / 3600).toFixed(1)}h`
    return `${(s / 86400).toFixed(1)}d`
  }

  const ms = (x: number | null) => (x == null || x === 0 ? '—' : x < 1000 ? `${Math.round(x)} ms` : `${(x / 1000).toFixed(1)} s`)

  // Bars scaled to the row's own busiest bucket; failures drawn on top.
  function bars(a: Activity) {
    const n = a.worked_buckets.length
    const top = Math.max(1, ...a.worked_buckets.map((p, i) => p + (a.failed_buckets[i] ?? 0)))
    return a.worked_buckets.map((p, i) => {
      const f = a.failed_buckets[i] ?? 0
      return { x: (i * 96) / Math.max(n, 1), w: 96 / Math.max(n, 1) - 0.8, p: (p / top) * 18, f: (f / top) * 18 }
    })
  }

  const failing = (r: Row) => r.upstream.filter((u) => u.ok === false)
  // Kinds that failed, split into ones a person should look at and ones the
  // daemon is not set up for (a caller asking for something switched off).
  const failedKinds = (r: Row) => r.kinds.filter((k) => k.activity.failed > 0 && !k.not_set_up).sort((a, b) => b.activity.failed - a.activity.failed)
  const notSetUp = (r: Row) => r.kinds.filter((k) => k.not_set_up && k.activity.total > 0)
  const notSetUpFailed = (r: Row) => notSetUp(r).reduce((n, k) => n + k.activity.failed, 0)
  const notSetUpTotal = (r: Row) => notSetUp(r).reduce((n, k) => n + k.activity.total, 0)
  const short = (kind: string) => kind.replace(/^percept\//, '')
  // Answering, but more than one job in ten failed in the last two hours,
  // leaving out calls for kinds the daemon is not set up to do.
  const struggling = (r: Row) => {
    if (!r.last2h) return false
    const failed = r.last2h.failed - notSetUpFailed(r)
    return failed * 10 > r.last2h.total - notSetUpTotal(r)
  }
  // Answering, but saying it is not ok, or an upstream failing, or struggling.
  const amber = (r: Row) => r.up && (r.ok === false || failing(r).length > 0 || struggling(r))
  const upCount = $derived(rows ? rows.filter((r) => r.up).length : 0)
</script>

<div class="page">
  <header class="top">
    {#if rows}
      <span class="meta">{upCount} of {rows.length} daemons answering{asked ? ` · asked ${asked.toLocaleTimeString()}` : ''}</span>
    {/if}
  </header>

  <main>
    <Machines {active} />
    {#if error && !rows}
      <p class="state">subtexture-ui's own server is not answering: {error}</p>
    {:else if !rows}
      <p class="state">asking the daemons…</p>
    {:else}
      <table>
        <thead>
          <tr>
            <th></th><th>daemon</th><th>version</th><th>auth</th><th>up for</th>
            <th class="num">last 2 h</th><th>every 5 min</th><th class="num">p95</th><th>depends on</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as r (r.name)}
            <tr class:down={!r.up} onclick={() => (open[r.name] = !open[r.name])} title={r.url}>
              <td><span class="dot" class:live={r.up && !amber(r)} class:warn={amber(r)} class:dead={!r.up}></span></td>
              <td><span class="name">{r.name}</span> <span class="what">{r.what}</span>{#if r.up && r.ok === false}<span class="err"> · not ok{r.trouble.length ? `: ${r.trouble.join(', ')}` : ''}</span>{/if}</td>
              {#if !r.up}
                <td colspan="7" class="err">{r.error ?? 'not answering'} <span class="dim">at {r.url}</span></td>
              {:else}
                <td>{r.version ?? '—'}</td>
                <td class:enforced={r.auth_mode === 'enforced'}>{r.auth_mode ?? '—'}</td>
                <td>{since(r)}</td>
                <td class="num">
                  {#if r.last2h}
                    {@const fk = failedKinds(r)}
                    {@const ns = notSetUp(r)}
                    {@const realFailed = r.last2h.failed - notSetUpFailed(r)}
                    <span title="{r.last2h.worked} worked, {r.last2h.failed} failed, {r.last2h.total} in all">{r.last2h.worked} of {r.last2h.total} worked</span>
                    {#if realFailed > 0}<div class="bad sub">{realFailed} failed{#if fk.length}: {fk.slice(0, 3).map((k) => `${short(k.kind)} ${k.activity.failed}`).join(', ')}{/if}</div>{/if}
                    {#if ns.length}<div class="dim sub">not set up: {ns.map((k) => `${short(k.kind)} ${k.activity.total}`).join(', ')}</div>{/if}
                  {:else}<span class="dim">—</span>{/if}
                </td>
                <td>
                  {#if r.last2h && r.last2h.worked_buckets.length}
                    <svg viewBox="0 0 96 18" width="96" height="18" aria-label="the last two hours, five minutes a bar">
                      {#each bars(r.last2h) as b}
                        <rect x={b.x} y={18 - b.p - b.f} width={b.w} height={b.p} class="p" />
                        <rect x={b.x} y={18 - b.f} width={b.w} height={b.f} class="f" />
                      {/each}
                    </svg>
                  {/if}
                </td>
                <td class="num">{r.last2h ? ms(r.last2h.p95_ms) : '—'}</td>
                <td>
                  {#each r.upstream as u (u.name)}
                    <span class="up" class:bad={u.ok === false} title={u.detail ?? u.at ?? ''}>{u.name}{#if u.status === 'busy'}<span class="dim"> · in a call</span>{/if}</span>
                  {/each}
                </td>
              {/if}
            </tr>
            {#if open[r.name] && r.up}
              <tr class="detail">
                <td></td>
                <td colspan="8">
                  <div class="dim">{r.url}{r.ms != null ? ` · answered in ${r.ms} ms` : ''}</div>
                  {#if r.writer}<div class="kind"><span class="kname">memory writer</span>{r.writer}</div>{/if}
                  {#each r.kinds as k (k.kind)}
                    <div class="kind">
                      <span class="kname">{k.kind}</span>
                      {k.activity.worked} of {k.activity.total} worked{#if k.not_set_up}<span class="dim"> · not set up</span>{:else if k.activity.failed}<span class="bad"> · {k.activity.failed} failed</span>{/if}
                      {#if k.activity.p95_ms}<span class="dim"> · p95 {ms(k.activity.p95_ms)}</span>{/if}
                    </div>
                  {/each}
                  {#each failing(r) as u (u.name)}
                    <div class="err">{u.name}: {u.detail ?? 'failed'}{u.at ? ` (${u.at})` : ''}</div>
                  {/each}
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
      <p class="dim foot">Click a row for its kinds of work and the detail of any failing upstream. "Not set up" is work a caller asked for that the daemon is switched off for; it does not turn a row amber. A dash is a field the daemon does not send.</p>
    {/if}
  </main>
</div>

<style>
  .page { display: flex; flex-direction: column; height: 100%; }
  .top { display: flex; align-items: baseline; gap: 0.9rem; padding: 0.45rem 0.9rem; border-bottom: 1px solid var(--rule-strong); white-space: nowrap; overflow: hidden; }
  .meta { font-size: 0.75rem; color: var(--ink-faint); }
  main { overflow: auto; padding: 1rem 0.9rem 2rem; }
  .state { padding: 1rem; color: var(--ink-soft); }
  table { border-collapse: collapse; font-size: 0.82rem; }
  th { text-align: left; font-weight: normal; color: var(--ink-faint); font-size: 0.72rem; padding: 0 0.9rem 0.4rem 0; border-bottom: 1px solid var(--rule); }
  td { padding: 0.45rem 0.9rem 0.45rem 0; border-bottom: 1px solid var(--rule); vertical-align: middle; white-space: nowrap; }
  tbody tr { cursor: pointer; }
  tbody tr:hover td { background: var(--paper-tint); }
  .num { text-align: right; font-variant-numeric: tabular-nums; }
  .name { font-family: var(--display); }
  .what { color: var(--ink-faint); font-size: 0.75rem; }
  .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; background: var(--rule-strong); }
  .dot.live { background: var(--live); }
  .dot.warn { background: var(--warn); }
  .dot.dead { background: var(--dead); }
  tr.down .name { color: var(--ink-faint); }
  .enforced { color: var(--live); }
  .bad { color: var(--dead); }
  .err { color: var(--warn); white-space: normal; }
  .dim { color: var(--ink-faint); }
  .up { margin-right: 0.6rem; color: var(--ink-soft); }
  .up.bad { color: var(--dead); }
  rect.p { fill: var(--ink-soft); }
  rect.f { fill: var(--dead); }
  tr.detail td { background: var(--paper-tint); cursor: default; white-space: normal; }
  .kind { margin: 0.2rem 0; }
  .kname { display: inline-block; min-width: 8rem; color: var(--ink-soft); }
  .foot { margin-top: 1rem; font-size: 0.75rem; }
  .sub { font-size: 0.72rem; text-align: right; }
</style>
