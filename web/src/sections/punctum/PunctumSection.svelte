<script lang="ts">
  // The punctum section: judging pictures two at a time, into the judge's
  // Punctum store. Two states: the setup, in the app's own panels, where
  // the question and the pictures are chosen; and the sitting, which covers
  // the whole window, because nothing should be on screen but the pictures.
  //
  // Zero lag is the point. Screens are fetched ahead, and the pictures of
  // the next three are downloaded and decoded before they are needed; the
  // very element that was decoded is the one put on screen. The clock for
  // decisionMilliseconds starts when the screen has been painted (two frames
  // after it is put up) and stops at the keystroke's own timestamp. Time
  // with the keys card open, or with the tab hidden, is not counted.
  //
  // Every sitting is on one axis, the question being asked; the axis goes
  // with every queue request, trial and reject. The familiar on screen says
  // whose pictures are shown, never whose choices these are: that is the
  // judge, set when the server starts.
  import { onMount } from 'svelte'
  import Edge from '../../shared/Edge.svelte'
  import Familiars from '../../shared/Familiars.svelte'
  import { sides, toggleSides } from '../../shared/sides.svelte'
  import { who } from '../../shared/who.svelte'
  import { readHash, writeHash } from '../../shared/hash'
  import type { SectionProps } from '../../shared/sections'
  import { getAxes, getHealth, getQueue, getSets, media, postJob, setIri, type Axis, type Health, type SetRow, type Slate } from './api'

  let { active }: SectionProps = $props()

  const AHEAD = 3
  /** How long the chosen screen stays up with its mark before the next one. */
  const FLASH_MS = 110
  /** A reject changes Pan, so its stamp stays a touch longer, still under a quarter second. */
  const REJECT_MS = 200
  /** The left arrow points at slot 0 and the right arrow at slot 1. Up and
   * down point at no picture, so they say something about both. */
  const ARROW_SLOT: Record<string, number> = { ArrowLeft: 0, ArrowRight: 1 }
  const LABELS = ['←', '→']
  const REFILL_BELOW = 6
  const PENDING_KEY = 'subtexture.punctum.pending'
  const FORMAT = 'duel'

  let health = $state<Health | null>(null)
  let healthError = $state<string | null>(null)
  let axes = $state<Axis[]>([])
  let axis = $state('punctum')
  const axisNow = $derived(axes.find((a) => a.slug === axis) ?? null)

  /** Whose pictures: the familiar on screen, or everyone's. */
  let everyone = $state(false)
  const entry = $derived(who.entries.find((e) => e.id === who.id) ?? null)
  const hasPan = $derived(!!entry?.apps.includes('pan'))
  const name = $derived(who.id?.split('/')[1] ?? null)
  const store = $derived(everyone || !hasPan ? '' : (who.id ?? ''))

  let sets = $state<SetRow[]>([])
  let setsFor = $state<string | null>(null)
  let setsNote = $state<string | null>(null)
  /** The chosen set's short name, within the familiar on screen. */
  let set = $state<string>(readHash('punctum')[2] ?? '')
  let setQuery = $state('')
  /** Newest first by default: the set made last is the one most likely wanted. */
  let setSort = $state<'new' | 'az' | 'size'>('new')

  let judging = $state(false)
  let help = $state(false)
  let current = $state.raw<{ slate: Slate; images: HTMLImageElement[] } | null>(null)
  let waiting = $state(false)
  /** Why the last sitting ended on its own. */
  let ended = $state<string | null>(null)
  let recorded = $state(0)
  let failing = $state<string | null>(null)
  /** Trials and rejects not yet accepted by punctumd, oldest first. Kept in
   * the browser, so closing the tab or punctumd being down loses nothing. */
  type Pending = { kind: 'trial' | 'reject'; runId: string; body: Record<string, unknown> }
  let pending = $state<Pending[]>(loadPending())
  /** What was just chosen, drawn over the screen it was chosen on. */
  let flash = $state.raw<{ kind: 'pick' | 'none' | 'skip' | 'reject'; slot: number | null } | null>(null)
  /** The sitting that just ended, for the "saved" line. */
  let lastRun = $state<{ runId: string; axis: string; choices: number; rejects: number; refused: number } | null>(null)

  let buffer: Slate[] = []
  let fetching = $state(false)
  let t0: number | null = null
  /** Time the clock was stopped on this screen: the keys card open, or the
   * tab hidden. `pauseFrom` is set while a pause is running. */
  let paused = 0
  let pauseFrom: number | null = null
  const held = () => help || document.hidden
  function pause(at: number) {
    if (t0 !== null && pauseFrom === null) pauseFrom = at
  }
  function resume(at: number) {
    if (pauseFrom === null || held()) return
    paused += at - pauseFrom
    pauseFrom = null
  }
  /** Pictures that failed to load. A screen with one is passed over, never
   * shown: the judge would pick the other side and log a win it never was. */
  const broken = new WeakSet<HTMLImageElement>()
  let runId = ''
  let epoch = 0 // bumped on every start, so a late fetch from an old sitting is dropped

  /** Every picture rejected since the page opened, plus any reject still
   * waiting to be sent. A screen with one of these on it is never shown. */
  const rejectedIds = new Set<string>()
  for (const p of loadPending()) if (p.kind === 'reject' && p.body.imageId) rejectedIds.add(String(p.body.imageId))
  /** The screens shown in this sitting, newest last. punctumd does not know
   * which screens this page holds or has just shown, so a refill can hand
   * the same pair back; those are dropped. */
  let shown: string[] = []
  const SHOWN_KEEP = 40
  const slateKey = (s: Slate) => s.candidates.map((c) => c.imageId).sort().join(' ')
  const hasRejected = (s: Slate) => s.candidates.some((c) => rejectedIds.has(c.imageId))

  function admit(slates: Slate[]) {
    const clean = slates.filter((s) => !hasRejected(s))
    const have = new Set([...buffer.map(slateKey), ...shown])
    const fresh: Slate[] = []
    for (const s of clean) {
      const k = slateKey(s)
      if (have.has(k)) continue
      have.add(k)
      fresh.push(s)
    }
    // A small set may truly have no new screen left. Rather than stall, take
    // the repeats, but never the screen that is up right now.
    const take = fresh.length || buffer.length ? fresh : clean.filter((s) => !current || slateKey(s) !== slateKey(current.slate))
    buffer.push(...take)
  }

  function loadPending(): Pending[] {
    try {
      return JSON.parse(localStorage.getItem(PENDING_KEY) ?? '[]') as Pending[]
    } catch {
      return []
    }
  }
  function savePending() {
    try {
      localStorage.setItem(PENDING_KEY, JSON.stringify(pending))
    } catch {
      /* the in-memory list still holds them */
    }
  }

  async function poll() {
    void loadAxes()
    try {
      health = await getHealth()
      healthError = null
    } catch (e) {
      healthError = (e as Error).message
    }
  }

  async function loadAxes() {
    try {
      axes = await getAxes()
    } catch {
      axes = []
    }
  }

  // The familiar's sets, from Pan's index. A store opened for the first
  // time is still being indexed; ask again until it is ready.
  $effect(() => {
    const s = store
    if (!active || !s) return
    if (setsFor !== s) {
      sets = []
      setsNote = 'loading sets…'
    }
    let stop = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const load = async () => {
      try {
        const ix = await getSets(s)
        if (stop) return
        if (ix.ready) {
          sets = ix.sets ?? []
          setsFor = s
          setsNote = null
          return
        }
        setsNote = ix.error ? `Pan: ${ix.error}` : 'Pan is indexing this store…'
      } catch (e) {
        if (stop) return
        setsNote = `Pan: ${(e as Error).message}`
      }
      timer = setTimeout(load, 3000)
    }
    load()
    return () => {
      stop = true
      clearTimeout(timer)
    }
  })

  // A set belongs to one familiar: choosing another clears it.
  let setOwner = who.id
  $effect(() => {
    if (who.id !== setOwner) {
      setOwner = who.id
      set = ''
      setQuery = ''
    }
  })

  $effect(() => {
    if (active) writeHash('punctum', [...(who.id?.split('/') ?? []), store ? set : null])
  })

  const shownSets = $derived.by(() => {
    const words = setQuery.toLowerCase().split(/\s+/).filter(Boolean)
    const rows = sets.filter((s) => words.every((w) => s.id.toLowerCase().includes(w)))
    const byName = (a: SetRow, b: SetRow) => a.id.localeCompare(b.id, undefined, { numeric: true })
    return rows.sort((a, b) => (setSort === 'size' ? b.count - a.count || byName(a, b) : setSort === 'new' ? b.last - a.last || byName(a, b) : byName(a, b)))
  })
  const setCount = $derived(sets.find((s) => s.id === set)?.count ?? null)

  /** The pointer is hidden while judging; moving the mouse brings it back
   * for a moment, with a button on each picture that copies its address. */
  let pointer = $state(false)
  let pointerTimer: ReturnType<typeof setTimeout> | undefined
  function onmove() {
    if (!judging) return
    pointer = true
    clearTimeout(pointerTimer)
    pointerTimer = setTimeout(() => (pointer = false), 2500)
  }
  let copied = $state<string | null>(null)
  /** Everything that identifies the screen on display, as one line. There
   * is no trial id yet: punctumd assigns one when the choice arrives. */
  function trialMetadata(slate: Slate): string {
    return [
      axis,
      FORMAT,
      slate.samplingStrategy ?? 'no sampling strategy given',
      ...(slate.stimulusId ? [`stimulus ${slate.stimulusId}`] : []),
      slate.candidates.map((c) => `<${c.imageId}>`).join(' '),
    ].join(' · ')
  }
  async function copyText(e: MouseEvent, text: string, key: string) {
    e.stopPropagation()
    try {
      await navigator.clipboard.writeText(text)
    } catch {
      const t = document.createElement('textarea')
      t.value = text
      document.body.appendChild(t)
      t.select()
      document.execCommand('copy')
      t.remove()
    }
    copied = key
    setTimeout(() => {
      if (copied === key) copied = null
    }, 1200)
    onmove()
  }

  function decode(slate: Slate): Promise<HTMLImageElement[]> {
    slate.images ??= Promise.all(
      slate.candidates.map(async (c) => {
        const img = new Image()
        img.src = media(c.mediaId, c.mediaStore)
        img.alt = ''
        img.draggable = false
        try {
          await img.decode()
        } catch {
          broken.add(img)
        }
        return img
      }),
    )
    return slate.images
  }

  /** The sitting's choice of pictures, fixed when it begins. */
  let sitting = { store: '', set: '' }

  async function refill() {
    if (fetching || buffer.length >= REFILL_BELOW) return
    fetching = true
    const mine = epoch
    let problem: string | null = null
    try {
      const q = new URLSearchParams({ axis, limit: '20' })
      if (sitting.store) q.set('panStore', sitting.store)
      if (sitting.store && sitting.set) q.set('setId', setIri(sitting.store, sitting.set))
      // What punctumd cannot know yet: pictures lined up here, the one on
      // screen, choices not yet sent, and rejects.
      const tail = (iri: unknown) => String(iri).split('/').pop() ?? ''
      const ex = new Set<string>([...rejectedIds].map(tail))
      for (const s of [...buffer, ...(current ? [current.slate] : [])]) for (const c of s.candidates) ex.add(c.mediaId)
      for (const p of pending) if (p.kind === 'trial') for (const c of p.body.candidates as { imageId: string }[]) ex.add(tail(c.imageId))
      ex.delete('')
      if (ex.size) q.set('excludeIds', [...ex].slice(0, 300).join(','))
      const r = await getQueue(q)
      if (mine !== epoch) return
      admit(r.slates)
    } catch (e) {
      if (mine === epoch && !current && !buffer.length) problem = (e as Error).message
    } finally {
      fetching = false
    }
    if (mine !== epoch) return
    if (!current && !buffer.length) {
      finish(problem ? `punctumd is not answering (${problem}). Your choices are kept and send when it is back.` : 'Nothing left to judge here: punctumd has no more screens for this choice of pictures.')
      return
    }
    buffer.slice(0, AHEAD).forEach(decode)
    if (!current) void advance()
  }

  async function advance() {
    t0 = null
    const mine = epoch
    let next: Slate | undefined
    let images: HTMLImageElement[] = []
    for (;;) {
      next = buffer.shift()
      void refill()
      if (!next) {
        current = null
        waiting = true
        return
      }
      buffer.slice(0, AHEAD).forEach(decode)
      images = await decode(next)
      if (mine !== epoch) return
      if (!images.some((i) => broken.has(i))) break
      // Nothing is recorded for it; the picture may only be slow or missing
      // from pand for now, so it is not rejected either.
      console.warn('punctum: passed over a screen with a picture that would not load', trialMetadata(next))
    }
    waiting = false
    current = { slate: next, images }
    shown.push(slateKey(next))
    if (shown.length > SHOWN_KEEP) shown = shown.slice(-SHOWN_KEEP)
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        if (current?.slate !== next) return
        t0 = performance.now()
        paused = 0
        pauseFrom = held() ? t0 : null
      }),
    )
  }

  function start() {
    if (!canBegin) return
    epoch++
    buffer = []
    shown = []
    current = null
    t0 = null
    sitting = { store, set: store ? set : '' }
    const d = new Date()
    const pad = (n: number) => String(n).padStart(2, '0')
    runId = `run-${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`
    lastRun = { runId, axis, choices: 0, rejects: 0, refused: 0 }
    ended = null
    judging = true
    waiting = true
    void refill()
  }

  function stop() {
    epoch++
    flash = null
    judging = false
    help = false
    current = null
    buffer = []
    void poll()
  }

  function finish(why: string) {
    stop()
    ended = why
  }

  function choose(outcome: string, winner: number | null, at: number) {
    if (!current || t0 === null) return
    const { slate } = current
    const stopped = paused + (pauseFrom !== null ? Math.max(0, at - pauseFrom) : 0)
    const body: Record<string, unknown> = {
      axisId: axis,
      runId,
      trialFormat: FORMAT,
      trialOutcome: outcome,
      candidates: slate.candidates.map((c) => ({ imageId: c.imageId, slotIndex: c.slotIndex, priorScore: c.priorScore })),
      decisionMilliseconds: Math.max(0, Math.round(at - t0 - stopped)),
    }
    if (winner !== null) body.winnerId = slate.candidates[winner].imageId
    if (slate.samplingStrategy) body.samplingStrategy = slate.samplingStrategy
    if (slate.stimulusId) body.stimulusId = slate.stimulusId
    pending = [...pending, { kind: 'trial', runId, body }]
    savePending()
    void send()
    if (lastRun) lastRun = { ...lastRun, choices: lastRun.choices + 1 }
    // Hold this screen just long enough to show the choice. The clock is
    // already stopped, and the next screen's starts only once it is painted.
    t0 = null
    flash = { kind: outcome === 'selected' ? 'pick' : outcome === 'none' ? 'none' : 'skip', slot: winner }
    const mine = epoch
    setTimeout(() => {
      if (mine !== epoch) return
      flash = null
      void advance()
    }, FLASH_MS)
  }

  /** Shift with an arrow: this picture should not be judged at all. The
   * screen is thrown away with no trial; punctumd marks the picture
   * rejected in Pan and sends a clean screen to show in its place. */
  function reject(slot: number) {
    if (!current || t0 === null) return
    const cand = current.slate.candidates[slot]
    if (!cand) return
    t0 = null
    rejectedIds.add(cand.imageId)
    buffer = buffer.filter((s) => !hasRejected(s))
    const body: Record<string, unknown> = { imageId: cand.imageId, format: FORMAT, axis }
    if (sitting.store) body.panStore = sitting.store
    if (sitting.store && sitting.set) body.setId = setIri(sitting.store, sitting.set)
    pending = [...pending, { kind: 'reject', runId, body }]
    savePending()
    void send()
    if (lastRun) lastRun = { ...lastRun, rejects: lastRun.rejects + 1 }
    flash = { kind: 'reject', slot }
    const mine = epoch
    setTimeout(() => {
      if (mine !== epoch) return
      flash = null
      void advance()
    }, REJECT_MS)
  }

  /** punctumd's clean screen, slotted in among the ones being preloaded. */
  function useReplacement(s: Slate | null | undefined) {
    if (!s || !judging || s.candidates.length !== 2) return
    const slate: Slate = { ...s }
    if (hasRejected(slate)) return
    buffer.splice(Math.min(AHEAD - 1, buffer.length), 0, slate)
    void decode(slate)
  }

  let sending = $state(false)
  async function send() {
    if (sending) return
    sending = true
    while (pending.length) {
      const job = pending[0]
      try {
        const r = await postJob(job.kind, job.body)
        pending = pending.slice(1)
        savePending()
        if (job.kind === 'trial') recorded++
        if (!pending.length && !judging) void loadAxes()
        else if (job.kind === 'reject' && job.runId === runId && judging && job.body.axis === axis) useReplacement(r?.replacementSlate)
        failing = null
      } catch (e) {
        failing = (e as Error).message
        // A 400 is punctumd refusing this one entry; holding it would block
        // every one after it. Anything else may pass, so it is retried.
        if ((e as { status?: number }).status === 400) {
          console.warn(`punctumd refused a ${job.kind}`, failing, job.body)
          pending = pending.slice(1)
          savePending()
          if (lastRun && job.runId === lastRun.runId) lastRun = { ...lastRun, refused: lastRun.refused + 1 }
          continue
        }
        await new Promise((r) => setTimeout(r, 3000))
      }
    }
    sending = false
  }

  function onkey(e: KeyboardEvent) {
    if (!active || e.metaKey || e.ctrlKey || e.altKey) return
    if (!judging) {
      const tag = (e.target as HTMLElement)?.tagName
      if (tag === 'SELECT' || tag === 'TEXTAREA') return
      if (tag === 'INPUT') {
        // Typing in the set search: enter takes the first match.
        if (e.key === 'Enter' && shownSets.length) {
          set = shownSets[0].id
          setQuery = ''
          ;(e.target as HTMLElement).blur()
          e.preventDefault()
        }
        return
      }
      if (e.key === 'Tab') {
        e.preventDefault()
        toggleSides()
        return
      }
      const n = Number(e.key)
      if (n >= 1 && n <= axes.length) axis = axes[n - 1].slug
      else if (e.key === 'Enter' && canBegin) start()
      else return
      e.preventDefault()
      return
    }
    if (e.key === 'Escape') return stop()
    if (e.key === 'Tab') return e.preventDefault()
    if (e.key === '?') {
      help = !help
      if (help) pause(e.timeStamp)
      else resume(e.timeStamp)
      return
    }
    // With the keys card open, the pictures are half covered: no choice
    // until it is closed.
    if (e.repeat || t0 === null || !current || help) return
    const k = e.key
    const at = e.timeStamp
    // All four answers sit under one hand: left and right pick, shift with
    // the same arrow rejects that picture, up cannot choose, down wants
    // neither. Space and n still work as up and down. punctumd learns from a
    // neither (a mild dislike of both); it learns nothing from a skip.
    const slot = ARROW_SLOT[k]
    let done = true
    if (!e.shiftKey && (k === 'ArrowUp' || k === ' ')) choose('skipped', null, at)
    else if (!e.shiftKey && (k === 'ArrowDown' || k === 'n')) choose('none', null, at)
    else if (slot !== undefined) e.shiftKey ? reject(slot) : choose('selected', slot, at)
    else done = false
    if (done) e.preventDefault()
  }

  // Leaving the app mid-sitting ends the sitting: its keys are the app's
  // only while it is on screen.
  $effect(() => {
    if (!active && judging) stop()
  })

  function put(node: HTMLElement, img: HTMLImageElement) {
    node.replaceChildren(img)
    return {
      update(next: HTMLImageElement) {
        node.replaceChildren(next)
      },
    }
  }

  $effect(() => {
    if (!active) return
    void poll()
    const iv = setInterval(() => {
      if (!judging) void poll()
    }, 10000)
    return () => clearInterval(iv)
  })

  onMount(() => {
    if (pending.length) void send()
    const vis = () => (document.hidden ? pause(performance.now()) : resume(performance.now()))
    document.addEventListener('visibilitychange', vis)
    return () => document.removeEventListener('visibilitychange', vis)
  })

  const lastRunSending = $derived(lastRun ? pending.filter((p) => p.runId === lastRun!.runId).length : 0)
  const plural = (n: number, word: string) => `${n.toLocaleString()} ${word}${n === 1 ? '' : 's'}`
  const ago = (t: number) => {
    const s = Date.now() / 1000 - t
    return s < 3600 ? `${Math.max(1, Math.round(s / 60))}m` : s < 86400 ? `${Math.round(s / 3600)}h` : `${Math.round(s / 86400)}d`
  }

  const up = $derived(!!health?.punctumd.up)
  const judge = $derived(health?.judge ?? null)
  /** A hash may name an axis punctumd does not have; that sitting would
   * record trials on a question nobody asked, so it cannot begin. */
  const axisKnown = $derived(!axes.length || !!axisNow)
  const canBegin = $derived(up && !!judge && axisKnown && (everyone || hasPan))
  const dot = $derived(failing && pending.length ? 'fail' : 'rec')
  const whose = $derived(everyone ? "everyone's pictures" : `${name ?? '…'}'s pictures`)
</script>

<svelte:window onkeydown={onkey} onmousemove={onmove} />

<div class="page" class:no-left={!sides.left} class:no-right={!sides.right}>
  <header class="top">
    {#if axisNow}<span class="stat"><b>{axisNow.title}</b> · {axisNow.prompt}</span>{/if}
    <span class="stat">{whose}{#if store && set}{' · set '}<b>{set}</b>{/if}</span>
    <span class="spacer"></span>
    {#if pending.length}<span class="stat warn">{pending.length} choice{pending.length === 1 ? '' : 's'} waiting to send</span>{/if}
    {#if judge}<span class="stat dim" title="the punctumd store every choice goes to">recording to <b>{judge}</b></span>{/if}
  </header>

  <Edge side="left" />
  <div class="left slot">
    <nav class="rail">
      <Familiars app="pan" />
      <section class="whose">
        <h2>pictures from</h2>
        <label><input type="radio" bind:group={everyone} value={false} /> {name ?? 'the familiar on screen'}</label>
        <label><input type="radio" bind:group={everyone} value={true} /> everyone</label>
        {#if !everyone && who.id && !hasPan}<p class="note">{name} has no Pan store.</p>{/if}
      </section>
      {#if store}
        <section class="setpick">
          <h2>set <span class="sub">{set ? '' : 'all of it'}</span></h2>
          {#if set}
            <p class="chosen"><b>{set}</b> <button class="clear" onclick={() => (set = '')}>all of it</button></p>
          {/if}
          <input type="search" placeholder={setsNote ?? `search ${sets.length} sets`} bind:value={setQuery} spellcheck="false" autocomplete="off" />
          <span class="sort">
            <button class:on={setSort === 'new'} onclick={() => (setSort = 'new')}>newest</button>
            <button class:on={setSort === 'az'} onclick={() => (setSort = 'az')}>a–z</button>
            <button class:on={setSort === 'size'} onclick={() => (setSort = 'size')}>biggest</button>
          </span>
        </section>
        <ul class="setlist">
          {#if setsNote}
            <li class="note">{setsNote}</li>
          {:else if !shownSets.length}
            <li class="note">{sets.length ? 'no set matches' : 'no sets in this store'}</li>
          {/if}
          {#each shownSets as s (s.id)}
            <li>
              <button class:on={set === s.id} onclick={() => (set = set === s.id ? '' : s.id)} title={s.id}>
                <span class="sname">{s.id}</span><span class="scount">{s.count}</span><span class="sage">{ago(s.last)}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      <span class="grow"></span>
      <footer>
        {#if healthError}
          <span class="dot dead"></span> subtexture-ui: {healthError}
        {:else if health && !up}
          <span class="dot dead"></span> punctumd not answering at {health.punctumd.url.replace('http://', '')}
        {:else if health}
          <span class="dot"></span> punctumd {health.punctumd.version ?? ''} · {health.punctumd.url.replace('http://', '')}
        {/if}
      </footer>
    </nav>
  </div>

  <main>
    {#if ended}
      <p class="ended">{ended}</p>
    {/if}

    {#if lastRun && (lastRun.choices || lastRun.rejects)}
      {@const n = lastRun.choices + lastRun.rejects}
      {@const words = [lastRun.choices ? plural(lastRun.choices, 'choice') : '', lastRun.rejects ? plural(lastRun.rejects, 'reject') : ''].filter(Boolean).join(' and ')}
      <section class="saved" class:busy={lastRunSending > 0}>
        {#if lastRunSending > 0}
          <p class="big">Saving… {lastRunSending} of {n} still to send</p>
          <p>
            {failing
              ? `punctumd is not answering (${failing}). They are kept in this browser and send by themselves when it is back; closing the tab is safe.`
              : 'This takes a moment. Leaving the page is safe; they send next time it opens.'}
          </p>
        {:else}
          <p class="big">✓ Saved in Punctum: {words} on {axes.find((a) => a.slug === lastRun?.axis)?.title ?? lastRun.axis}.</p>
          <p>
            In {judge ?? 'the judge'}'s Punctum store{lastRun.rejects ? '; rejected pictures are marked rejected in their own Pan stores' : ''}.
            {#if lastRun.refused}{lastRun.refused} refused by punctumd and not kept (see the browser console).{/if}
          </p>
        {/if}
      </section>
    {/if}

    <section class="axes">
      <h2>the question</h2>
      {#each axes as a, i (a.slug)}
        <button class:on={axis === a.slug} onclick={() => (axis = a.slug)}>
          <kbd>{i + 1}</kbd>
          <span class="atitle">{a.title}</span>
          <span class="aprompt">{a.prompt}</span>
          <span class="atrials">{a.trials ? plural(a.trials, 'trial') : 'no trials yet'}</span>
        </button>
      {:else}
        <p class="note">{up ? 'asking punctumd for its questions…' : 'punctumd is not answering, so there are no questions to ask'}</p>
      {/each}
      {#if !axisKnown}<p class="nogo">punctumd has no axis called “{axis}”; choose one above</p>{/if}
    </section>

    <section class="begin">
      <button class="go" disabled={!canBegin} onclick={start}>begin <kbd>enter</kbd></button>
      <span class="what">
        {axisNow?.title ?? axis} · {whose}{#if store}{set ? ` · ${set}${setCount != null ? ` (${setCount})` : ''}` : ' · every set'}{/if}
      </span>
      {#if health && !up}
        <p class="nogo">punctumd is not answering, so there are no screens to judge.</p>
      {:else if health && !judge}
        <p class="nogo">{health.judgeError}</p>
      {:else if !everyone && who.id && !hasPan}
        <p class="nogo">{name} has no Pan store to judge; choose another familiar or everyone.</p>
      {/if}
    </section>

    <section class="keys-ref">
      <h2>keys</h2>
      <p><b>pick</b> ← or →, the arrow that points at it</p>
      <p><b>reject</b> shift + that arrow: a misgeneration that should not be in the data. Marks it rejected in Pan; that screen counts for nothing</p>
      <p><b>can't choose</b> ↑ (or space): the two are too close to call. Nothing is learned from that screen</p>
      <p><b>neither</b> ↓ (or n): neither answers the question. Counts as a mild dislike of both</p>
      <p><b>always</b> esc finish, back here · ? keys, and the clock stops while they show</p>
      <p><b>here</b> 1–{Math.max(axes.length, 1)} the question · enter begin · tab the side panels</p>
    </section>
  </main>

  <div class="right slot">
    <aside class="inspector">
      <section>
        <h2>recording</h2>
        <dl>
          <dt>judge</dt><dd>{judge ?? '—'}</dd>
          <dt>punctumd</dt><dd class:warn={health && !up}>{health ? (up ? `up${health.punctumd.version ? ` · ${health.punctumd.version}` : ''}` : 'down') : '…'}</dd>
          <dt>screens</dt><dd>{health?.queue ? 'ready' : '—'}</dd>
          <dt>token</dt><dd>{health ? (health.identity.sending ? 'sent' : 'none (permissive)') : '…'}</dd>
          <dt>this visit</dt><dd>{plural(recorded, 'choice')} recorded</dd>
          <dt>waiting</dt><dd class:warn={pending.length > 0}>{pending.length}</dd>
        </dl>
        {#if failing && pending.length}<p class="nogo">{failing}</p>{/if}
      </section>
      {#if axes.length}
        <section>
          <h2>trials per question</h2>
          <dl>
            {#each axes as a (a.slug)}
              <dt>{a.title}</dt><dd>{a.trials.toLocaleString()}</dd>
            {/each}
          </dl>
        </section>
      {/if}
    </aside>
  </div>
  <Edge side="right" />
</div>

{#if judging && active}
  <div class="stage" class:help class:pointer>
    <span class="dot2 {dot}"></span>
    <!-- The question being answered, quiet in the corner, always there. -->
    <span class="ask">{axisNow?.prompt ?? axis}</span>
    {#if fetching || (sending && pending.length)}
      <span class="busy2">{fetching ? 'loading' : 'saving'}</span>
    {/if}
    {#if current}
      {#each current.images as img, i (current.slate.candidates[i].imageId)}
        {@const chosen = flash?.slot === i}
        <div
          class="cell"
          class:chosen={chosen && flash?.kind === 'pick'}
          class:lost={(flash?.kind === 'pick' && !chosen) || flash?.kind === 'none' || (flash?.kind === 'reject' && !chosen)}
          class:rejected={chosen && flash?.kind === 'reject'}
        >
          <div class="pic" use:put={img}></div>
          {#if pointer && !flash}
            {@const iri = current.slate.candidates[i].imageId}
            <button
              class="iri"
              class:done={copied === iri}
              tabindex="-1"
              title="copy <{iri}>"
              onmousedown={(e) => e.preventDefault()}
              onclick={(e) => copyText(e, `<${iri}>`, iri)}>{copied === iri ? 'copied' : `iri · ${iri.split('/').pop()}`}</button
            >
          {/if}
          {#if !flash}<span class="hint {i ? 'east' : 'west'}">{LABELS[i]}</span>{/if}
          {#if flash?.kind === 'reject' && chosen}
            <span class="stamp">rejected<small>out of Pan · screen discarded</small></span>
          {:else if flash && (chosen || flash.kind === 'none')}
            <span class="mark {flash.kind === 'none' ? 'x' : 'tick'}">{flash.kind === 'none' ? '✕' : '✓'}</span>
          {/if}
        </div>
      {/each}
      {#if flash?.kind === 'skip'}<span class="mark skip">can't choose</span>{/if}
      {#if !flash}
        <span class="strip">← → pick &nbsp;·&nbsp; ↑ can't choose &nbsp;·&nbsp; ↓ neither &nbsp;·&nbsp; shift+arrow rejects that one</span>
        <button
          class="meta"
          class:done={copied === 'meta'}
          tabindex="-1"
          title={trialMetadata(current.slate)}
          onmousedown={(e) => e.preventDefault()}
          onclick={(e) => current && copyText(e, trialMetadata(current.slate), 'meta')}>{copied === 'meta' ? 'copied' : 'copy trial metadata'}</button
        >
      {/if}
    {:else if waiting}
      <span class="wait"></span>
    {/if}
    {#if !flash}
      <span class="exit"><kbd>esc</kbd> finish <span class="why">· each choice saves as you make it</span></span>
    {/if}
    {#if help}
      <aside class="keys">
        <p class="small">{axisNow?.title ?? axis}: {axisNow?.prompt ?? ''} · the clock is stopped while this is open</p>
        <p><b>← →</b> pick that one <b>shift + ← →</b> reject that one</p>
        <p><b>↑</b> can't choose <b>↓</b> neither <b>esc</b> finish <b>?</b> hide, then choose</p>
        <p class="small">
          recording to {judge}
          {#if pending.length} · {pending.length} waiting to send{/if}
          {#if failing} · {failing}{/if}
        </p>
      </aside>
    {/if}
  </div>
{/if}

<style>
  .page {
    --left: var(--left-w);
    --right: 20rem;
    display: grid;
    grid-template-columns: var(--edge-w) var(--left) 1fr var(--right) var(--edge-w);
    grid-template-rows: auto 1fr;
    height: 100%;
  }
  .page.no-left { --left: 0px; }
  .page.no-right { --right: 0px; }
  .top {
    grid-column: 1 / -1;
    display: flex;
    align-items: baseline;
    gap: 1.1rem;
    padding: 0.45rem 0.9rem;
    border-bottom: 1px solid var(--rule-strong);
    white-space: nowrap;
    overflow: hidden;
    font-family: var(--mono);
    font-size: 0.75rem;
    color: var(--ink-soft);
  }
  .top b { color: var(--ink); font-weight: 600; }
  .stat.warn { color: var(--warn); }
  .stat.dim { color: var(--ink-faint); }
  .spacer { flex: 1; }
  .left { grid-column: 2; grid-row: 2; }
  main { grid-column: 3; grid-row: 2; min-width: 0; min-height: 0; overflow-y: auto; padding: 1.2rem 1.6rem 3rem; }
  .right { grid-column: 4; grid-row: 2; }

  .rail { display: flex; flex-direction: column; border-right: 1px solid var(--rule); min-height: 0; height: 100%; }
  .rail section { padding: 0.8rem 0.75rem; border-bottom: 1px solid var(--rule); }
  .grow { flex: 1; }
  .rail footer { padding: 0.6rem 0.75rem; border-top: 1px solid var(--rule); font-family: var(--mono); font-size: 0.68rem; color: var(--ink-soft); }
  .dot { display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: var(--live); margin-right: 0.3rem; }
  .dot.dead { background: var(--dead); }

  h2 {
    font-family: var(--mono);
    font-size: 0.72rem;
    font-weight: 400;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--ink-soft);
    margin: 0 0 0.5rem;
  }
  h2 .sub { text-transform: none; letter-spacing: 0; color: var(--ink-faint); margin-left: 0.6rem; }
  .note { color: var(--ink-faint); font-size: 0.75rem; margin: 0.3rem 0 0; }
  .nogo { color: var(--warn); font-size: 0.8rem; margin: 0.5rem 0 0; }
  kbd { font-family: var(--mono); font-size: 0.72em; border: 1px solid currentColor; padding: 0 0.35em; border-radius: 2px; opacity: 0.7; }

  .whose label { display: block; font-size: 0.82rem; color: var(--ink); padding: 0.1rem 0; cursor: pointer; }
  .whose input { accent-color: var(--ink-soft); margin-right: 0.35rem; }

  .setpick { display: grid; gap: 0.45rem; border-bottom: 0 !important; padding-bottom: 0.4rem !important; }
  .setpick .chosen { margin: 0; font-family: var(--mono); font-size: 0.72rem; overflow-wrap: anywhere; color: var(--sel-ink); }
  .setpick .clear, .sort button {
    font: 0.68rem var(--mono);
    background: none;
    color: var(--ink-soft);
    border: 1px solid var(--rule-strong);
    border-radius: 2px;
    padding: 0.05rem 0.4rem;
    cursor: pointer;
  }
  .sort { display: flex; gap: 0.3rem; }
  .sort button.on { background: var(--sel); color: var(--sel-ink); }
  .setpick input {
    font: 0.78rem var(--mono);
    background: var(--paper-tint);
    color: var(--ink);
    border: 1px solid var(--rule-strong);
    padding: 0.3rem 0.45rem;
    width: 100%;
    box-sizing: border-box;
  }
  .setlist { list-style: none; margin: 0; padding: 0 0 0.5rem; overflow-y: auto; flex: 0 1 auto; min-height: 6rem; border-bottom: 1px solid var(--rule); }
  .setlist .note { padding: 0.3rem 0.75rem; }
  .setlist button {
    display: grid;
    grid-template-columns: 1fr auto 2.2rem;
    gap: 0.45rem;
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    padding: 0.18rem 0.75rem;
    font: 0.7rem var(--mono);
    color: var(--ink-soft);
    cursor: pointer;
  }
  .setlist button:hover { background: var(--paper-tint); color: var(--ink); }
  .setlist button.on { background: var(--sel); color: var(--sel-ink); }
  .sname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .scount, .sage { color: var(--ink-faint); text-align: right; }

  main section { max-width: 52rem; margin: 0 0 1.6rem; }
  .axes { display: grid; }
  .axes button {
    font: inherit;
    background: none;
    color: var(--ink);
    border: 0;
    border-top: 1px solid var(--rule);
    padding: 0.5rem 0.6rem;
    text-align: left;
    cursor: pointer;
    display: grid;
    grid-template-columns: 2rem 11rem 1fr auto;
    gap: 0.6rem;
    align-items: baseline;
  }
  .axes button:last-of-type { border-bottom: 1px solid var(--rule); }
  .axes button:hover { background: var(--paper-tint); }
  .axes button.on { background: var(--sel); color: var(--sel-ink); }
  .atitle { font-family: var(--display); }
  .aprompt { color: var(--ink-soft); font-size: 0.85rem; }
  .atrials { color: var(--ink-faint); font: 0.7rem var(--mono); }

  .begin { display: flex; flex-wrap: wrap; align-items: baseline; gap: 1rem; }
  .begin .nogo { flex-basis: 100%; }
  .go {
    font-family: var(--display);
    font-size: 1.15rem;
    padding: 0.45rem 1.4rem;
    background: var(--ink);
    color: var(--paper);
    border: 0;
    border-radius: 3px;
    cursor: pointer;
  }
  .go:disabled { opacity: 0.3; cursor: default; }
  .what { color: var(--ink-soft); font-size: 0.85rem; overflow-wrap: anywhere; }

  .keys-ref p { margin: 0.25rem 0; font-size: 0.82rem; color: var(--ink-soft); }
  .keys-ref b { color: var(--ink); font-weight: 600; display: inline-block; min-width: 7rem; }

  .ended { color: var(--warn); max-width: 52rem; margin: 0 0 1.2rem; }
  .saved { border: 1px solid var(--live); padding: 0.6rem 0.9rem; }
  .saved.busy { border-color: var(--warn); }
  .saved p { margin: 0.2rem 0; font-size: 0.82rem; color: var(--ink-soft); }
  .saved .big { font-size: 0.95rem; color: var(--ink); }

  .inspector { border-left: 1px solid var(--rule); overflow-y: auto; height: 100%; }
  .inspector section { padding: 0.8rem 0.9rem; border-bottom: 1px solid var(--rule); }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 0.15rem 0.8rem; margin: 0; font-family: var(--mono); font-size: 0.72rem; }
  dt { color: var(--ink-faint); }
  dd { margin: 0; text-align: right; color: var(--ink); overflow-wrap: anywhere; }
  dd.warn { color: var(--warn); }

  /* ---- the sitting: pictures and nothing else, over the whole window ---- */
  .stage {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    grid-template: 1fr / 1fr 1fr;
    gap: 1.2vmin;
    padding: 1.2vmin;
    box-sizing: border-box;
    background: #141414;
    cursor: none;
  }
  .stage.pointer { cursor: default; }
  /* Two equal boxes keep it a fair fight: a picture shown bigger looks more
     detailed, and would win for that alone. */
  .cell { position: relative; min-width: 0; min-height: 0; }
  .pic { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; }
  .pic :global(img) { max-width: 100%; max-height: 100%; object-fit: contain; user-select: none; transition: opacity 0.08s; }
  .chosen .pic :global(img) { outline: 8px solid #fff; outline-offset: -8px; }
  .lost .pic :global(img) { opacity: 0.22; }
  .mark {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: 22vmin;
    height: 22vmin;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font: 14vmin/1 system-ui, sans-serif;
    pointer-events: none;
    z-index: 2;
    animation: pop 0.08s ease-out;
  }
  .mark.tick { background: #fff; color: #000; }
  .mark.x { background: rgba(0, 0, 0, 0.75); color: #e0604f; border: 3px solid #e0604f; }
  .mark.skip {
    position: fixed;
    width: auto;
    height: auto;
    border-radius: 0;
    padding: 0.4em 1em;
    background: rgba(0, 0, 0, 0.75);
    color: #ccc;
    font: 5vmin/1 var(--display);
  }
  @keyframes pop {
    from { transform: translate(-50%, -50%) scale(0.7); opacity: 0.4; }
  }
  /* each label sits on the edge its arrow points to */
  .hint {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    padding: 0.15em 0.6em;
    background: rgba(0, 0, 0, 0.55);
    color: rgba(255, 255, 255, 0.75);
    font: 1.05rem/1.4 var(--mono);
    pointer-events: none;
  }
  .hint.west { left: 0.6vmin; }
  .hint.east { right: 0.6vmin; }
  .strip {
    position: fixed;
    bottom: 0;
    left: 50%;
    transform: translateX(-50%);
    padding: 0.2em 1em;
    color: rgba(255, 255, 255, 0.45);
    font: 0.8rem/1.6 var(--mono);
    white-space: nowrap;
    pointer-events: none;
  }
  .meta {
    position: fixed;
    bottom: 4px;
    right: 8px;
    z-index: 3;
    font: 0.68rem var(--mono);
    background: none;
    color: rgba(255, 255, 255, 0.45);
    border: 1px solid #3a3a3a;
    padding: 0.1rem 0.45rem;
    cursor: pointer;
  }
  .meta:hover { color: #fff; border-color: #888; }
  .meta.done, .iri.done { color: #8c8; border-color: #8c8; }
  .exit {
    position: fixed;
    top: 6px;
    right: 10px;
    z-index: 2;
    color: rgba(255, 255, 255, 0.55);
    font: 0.8rem/1.4 var(--mono);
    pointer-events: none;
  }
  .exit kbd { opacity: 1; margin-right: 0.3em; }
  .exit .why { color: rgba(255, 255, 255, 0.35); }
  .rejected .pic :global(img) { filter: grayscale(1) brightness(0.45); outline: 8px solid #e0604f; outline-offset: -8px; }
  .stamp {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%) rotate(-8deg);
    z-index: 2;
    pointer-events: none;
    padding: 0.25em 0.7em 0.35em;
    border: 0.6vmin solid #e0604f;
    color: #e0604f;
    background: rgba(0, 0, 0, 0.7);
    font: 9vmin/1 var(--display);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    text-align: center;
    animation: slam 0.1s ease-out;
  }
  .stamp small { display: block; margin-top: 0.4em; font-size: 1.5vmin; letter-spacing: 0.1em; }
  @keyframes slam {
    from { transform: translate(-50%, -50%) rotate(-8deg) scale(1.6); opacity: 0; }
  }
  .ask {
    position: fixed;
    top: 4px;
    left: 76px;
    max-width: calc(50vw - 90px);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    z-index: 2;
    color: rgba(255, 255, 255, 0.5);
    font: 0.8rem/1.4 var(--display);
    pointer-events: none;
  }
  .dot2 { position: fixed; top: 8px; left: 8px; width: 6px; height: 6px; border-radius: 50%; z-index: 2; }
  .dot2.rec { background: #3a3a3a; }
  .dot2.fail { background: #a00; }
  .busy2 {
    position: fixed;
    top: 4px;
    left: 20px;
    font: 0.62rem var(--mono);
    letter-spacing: 0.08em;
    color: #555;
    z-index: 2;
    animation: breathe 1.2s ease-in-out infinite;
  }
  @keyframes breathe {
    50% { opacity: 0.25; }
  }
  .iri {
    position: absolute;
    left: 6px;
    bottom: 6px;
    z-index: 3;
    font: 0.68rem var(--mono);
    background: rgba(0, 0, 0, 0.7);
    color: #ddd;
    border: 1px solid #555;
    padding: 0.15rem 0.45rem;
    cursor: pointer;
  }
  .iri:hover { color: #fff; border-color: #aaa; }
  .keys {
    position: fixed;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 4;
    background: rgba(10, 10, 10, 0.92);
    border: 1px solid #444;
    padding: 1rem 1.4rem;
    color: #ddd;
    font: 0.95rem/1.7 var(--mono);
  }
  .keys p { margin: 0.2rem 0; }
  .keys b { color: #fff; margin-right: 0.3rem; }
  .keys b + b, .keys p b:not(:first-child) { margin-left: 1rem; }
  .keys .small { font-size: 0.75rem; color: #888; }
  .wait { position: fixed; inset: 0; }
</style>
