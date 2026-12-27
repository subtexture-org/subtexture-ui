<script lang="ts">
  // The Pan section: look through a Pan store fast, and rate it from the
  // keyboard. Ported from pan-ui's Library; the Lab and Config stay out
  // (per goodlux). Talks only to /api/pan, which talks only to pand.
  import Edge from '../../shared/Edge.svelte'
  import { sides, setSides } from '../../shared/sides.svelte'
  import { onMount, untrack } from 'svelte'
  import { who } from '../../shared/who.svelte'
  import LeftRail from './LeftRail.svelte'
  import EveryoneRail from './EveryoneRail.svelte'
  import Grid from './Grid.svelte'
  import Loupe from './Loupe.svelte'
  import MarkToast from './MarkToast.svelte'
  import Inspector from './Inspector.svelte'
  import Filmstrip from './Filmstrip.svelte'
  import VideoGrid from './VideoGrid.svelte'
  import VideoPlayer from './VideoPlayer.svelte'
  import VideoInfo from './VideoInfo.svelte'
  import Copy from './Copy.svelte'
  import FilterBar from './FilterBar.svelte'
  import { apply as applyFilter, readFilter, writeFilter, type Filter } from './filter'
  import { getStores, getIndex, getImages, getEveryone, getHealth, getVideos, getRegions, mark, setOpenStore, setStoresById, where, search, SEG_BUSY } from './api'
  import type { SearchQuery, Found } from './api'
  import SearchBar from './SearchBar.svelte'
  import type { Regions } from './api'
  import SegPanel from './SegPanel.svelte'
  import type { Store, IndexState, Images, Health, Videos, Everyone } from './api'
  import { count } from './format'
  import { readHash as readAddress, writeHash as writeAddress } from '../../shared/hash'
  import type { SectionProps } from '../../shared/sections'

  let { active }: SectionProps = $props()

  let stores = $state<Store[]>([])
  let storesError = $state<string | null>(null)
  let health = $state<Health | null>(null)
  let current = $state<Store | null>(null)
  let index = $state<IndexState | null>(null)
  let set = $state<string | null>(null)

  // The everyone view: every store's pictures in one timeline, from a time
  // on, for one pass over all of them (per goodlux). No store is open; each
  // picture keeps its own, and its marks go there. A store can be left out.
  const EVERYONE: Store = { id: 'everyone', name: 'everyone', root: '', is_default: false, images: null, captions: null, embeddings: null }
  const SINCE_KEY = 'subtexture.pan.everyone.since'
  const HIDDEN_KEY = 'subtexture.pan.everyone.hidden'
  let everyone = $state(false)
  let since = $state(localStorage.getItem(SINCE_KEY) ?? '')
  let hidden = $state<string[]>(JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? '[]'))
  /** The last answer, before stores were left out: the rail counts from it. */
  let everyoneAll = $state.raw<Everyone | null>(null)
  const everyoneCounts = $derived.by(() => {
    if (!everyoneAll) return []
    const n = everyoneAll.stores.map(() => 0)
    for (const k of everyoneAll.si) n[k]++
    return everyoneAll.stores.map((id, k) => ({ id, n: n[k] })).sort((a, b) => b.n - a.n || a.id.localeCompare(b.id))
  })
  /** The store a picture lives in, in either view. */
  const storeOf = (id: string): string | null => (everyone ? where(id) : (current?.id ?? null))

  // Videos sit beside photos, not among them: their own list, sets and
  // viewer (per goodlux). A store holds tens, so they are asked of
  // pand whole and fresh, with no index.
  let kind = $state<'photos' | 'videos'>('photos')
  let videos = $state<Videos | null>(null)
  let videosError = $state<string | null>(null)
  let vset = $state<string | null>(null)
  let vcursor = $state(0)
  let playing = $state(false)
  let paused = $state(false)
  let vcols = $state(1)
  const vlist = $derived(videos ? (vset ? videos.videos.filter((v) => v.sets.includes(vset!)) : videos.videos) : [])
  const vhere = $derived(vlist[vcursor] ?? null)
  // The clips made from the photo under the cursor, newest first. The clip
  // holds the link to its still; this reads the same link from the image's
  // end, so pand needs nothing new (per goodlux).
  const clipsHere = $derived.by(() => {
    const id = images && cursor >= 0 ? images.ids[cursor] : null
    return id && videos ? videos.videos.filter((v) => v.stills.includes(id)) : []
  })
  /** The open clips as the filmstrip reads them: ids, stars, flags. */
  const vstrip = $derived({ ids: vlist.map((v) => v.id), rating: vlist.map((v) => v.rating), flag: vlist.map((v) => v.flag) })
  // Raw, not deep: 200,000-long columns would cost a proxy per element. A
  // mark replaces the column it changes, which is what tells the page.
  // `loaded` is the whole set; `images` is what the filter lets through,
  // and is what every view and the cursor work on.
  let loaded = $state.raw<Images | null>(null)
  // A search in force: the grid shows its hits, nearest first, in place of
  // the set's images. Opening another store or set ends it.
  let query = $state<SearchQuery | null>(null)
  let searching = $state(false)
  let filter = $state<Filter>(readFilter())
  const images = $derived(loaded ? applyFilter(loaded, filter) : null)
  let imagesError = $state<string | null>(null)
  let cursor = $state(0)
  let mode = $state<'grid' | 'loupe'>('grid')

  // SAM 3's regions over the loupe, on S (per goodlux). The choice
  // is remembered. Regions are asked for once the cursor rests, and kept
  // for the last images seen so stepping back is free.
  let seg = $state(readSeg())
  function readSeg(): boolean {
    try {
      return localStorage.getItem('pan.seg') === '1'
    } catch {
      return false
    }
  }
  function toggleSeg() {
    seg = !seg
    try {
      localStorage.setItem('pan.seg', seg ? '1' : '0')
    } catch {}
    if (!seg) segOnly = null
  }
  // The render request and the caption, side by side over the loupe, on T,
  // with a slider for how strongly they sit there (per goodlux).
  // Both are remembered.
  let text = $state(readText())
  type TextOverlayState = { on: boolean; opacity: number; colour: boolean }
  function readText(): TextOverlayState {
    try {
      const o = Number(localStorage.getItem('pan.textOpacity'))
      return { on: localStorage.getItem('pan.text') === '1', opacity: o >= 0.15 && o <= 1 ? o : 0.5, colour: localStorage.getItem('pan.textColour') !== '0' }
    } catch {
      return { on: false, opacity: 0.5, colour: true }
    }
  }
  function setText(t: Partial<TextOverlayState>) {
    text = { ...text, ...t }
    try {
      localStorage.setItem('pan.text', text.on ? '1' : '0')
      localStorage.setItem('pan.textOpacity', String(text.opacity))
      localStorage.setItem('pan.textColour', text.colour ? '1' : '0')
    } catch {}
  }
  // The pose stage's skeletons over the loupe, on O (per goodlux).
  let pose = $state(readPose())
  function readPose(): boolean {
    try {
      return localStorage.getItem('pan.pose') === '1'
    } catch {
      return false
    }
  }
  function togglePose() {
    pose = !pose
    try {
      localStorage.setItem('pan.pose', pose ? '1' : '0')
    } catch {}
  }
  let regions = $state<Regions | null>(null)
  let regionsError = $state<string | null>(null)
  let regionsLoading = $state(false)
  let segHover = $state<string | null>(null)
  let segOnly = $state<string | null>(null)
  const regionCache = new Map<string, Regions>()
  // The filmstrips can be put away, each remembered across reloads. The
  // side panels are shared with every section (shared/sides). The photo and
  // video filmstrips are put away separately: hiding one must not hide the
  // other (per goodlux).
  type Panels = { film: boolean; vfilm: boolean }
  let panels = $state<Panels>(readPanels())
  function readPanels(): Panels {
    try {
      const v = JSON.parse(localStorage.getItem('pan.panels') ?? '{}')
      return { film: v.film !== false, vfilm: v.vfilm !== false }
    } catch {
      return { film: true, vfilm: true }
    }
  }
  function setPanels(p: Partial<Panels>) {
    panels = { ...panels, ...p }
    try {
      localStorage.setItem('pan.panels', JSON.stringify(panels))
    } catch {}
  }
  /** Tab: both sides away, or both back. Shift+Tab: the same, filmstrip too. */
  function togglePanels(all: boolean) {
    const anyOpen = sides.left || sides.right || (all && filmOn)
    setSides({ left: !anyOpen, right: !anyOpen })
    if (all) setPanels({ [filmKey]: !anyOpen })
  }
  const filmKey = $derived(kind === 'videos' ? 'vfilm' : 'film')
  const filmOn = $derived(panels[filmKey])
  const filmEdge = $derived(kind === 'photos' ? mode === 'loupe' : playing)
  const filmShown = $derived(filmOn && filmEdge)
  let dir = $state(1)
  let cols = $state(1)
  let size = $state(readSize())
  let markError = $state<string | null>(null)

  function readSize(): number {
    try {
      return Number(localStorage.getItem('pan.size')) || 180
    } catch {
      return 180
    }
  }
  function setSize(n: number) {
    size = Math.max(80, Math.min(480, n))
    try {
      localStorage.setItem('pan.size', String(size))
    } catch {}
  }

  // The address bar carries store, set and image, so a view can be sent to
  // someone or come back after a reload: #<org>/<store>/<set>/<image>, with an
  // empty set for All photos. Videos are #<org>/<store>/@videos[:<set>]/<video>;
  // no image set id starts with @.
  const VIDEOS = '@videos'
  function writeHash() {
    if (!current || everyone) return
    if (kind === 'videos') writeAddress('pan', [...current.id.split('/'), vset ? `${VIDEOS}:${vset}` : VIDEOS, vhere?.id ?? ''])
    else writeAddress('pan', [...current.id.split('/'), set ?? '', images?.ids[cursor] ?? ''])
  }
  function readHash(): [string | null, string | null, string | null] {
    const [o, s, t, i] = readAddress('pan')
    return [o && s ? `${o}/${s}` : null, t || null, i || null]
  }

  let indexTimer: ReturnType<typeof setTimeout> | undefined
  async function openStore(s: Store, wantSet: string | null = null, wantId: string | null = null) {
    clearTimeout(indexTimer)
    everyone = false
    everyoneAll = null
    current = s
    setOpenStore(s.id)
    query = null
    index = null
    loaded = null
    imagesError = null
    videos = null
    videosError = null
    playing = false
    let wantVideo: string | null = null
    if (wantSet === VIDEOS || wantSet?.startsWith(`${VIDEOS}:`)) {
      kind = 'videos'
      vset = wantSet.slice(VIDEOS.length + 1) || null
      wantVideo = wantId
      wantSet = null
      wantId = null
    } else {
      kind = 'photos'
      vset = null
    }
    set = wantSet
    cursor = 0
    vcursor = 0
    mode = 'grid'
    loadVideos(s.id, wantVideo)
    writeHash()
    await pollIndex(s.id, wantId)
  }

  /** Ask pand for the store's videos; keep the cursor on keepId. */
  /** Marks made while a list is being fetched. The list answers for the
   *  moment it was read, so a key pressed while it was on its way would be
   *  undone when it lands; these are laid over it again (found,
   *  with the same gap on the server). Kept only while a fetch is open. */
  type Made = { kind: 'photos' | 'videos'; id: string; m: { rating?: number; flag?: number } }
  let made: Made[] = []
  let fetching = 0
  function fetchBegin(): number {
    fetching++
    return made.length
  }
  function fetchEnd() {
    if (--fetching <= 0) {
      fetching = 0
      made = []
    }
  }
  function remember(kind: Made['kind'], id: string, m: Made['m']) {
    if (fetching) made.push({ kind, id, m })
  }
  /** Lay the marks made since `from` over freshly fetched columns. */
  function relay<T extends { ids: string[]; rating: number[]; flag: number[] }>(im: T, from: number): T {
    for (const x of made.slice(from)) {
      if (x.kind !== 'photos') continue
      const j = im.ids.indexOf(x.id)
      if (j < 0) continue
      if (x.m.rating !== undefined) im.rating[j] = x.m.rating
      if (x.m.flag !== undefined) im.flag[j] = x.m.flag
    }
    return im
  }

  async function loadVideos(store: string, keepId: string | null = vhere?.id ?? null) {
    const from = fetchBegin()
    try {
      const v = await getVideos(store)
      if (current?.id !== store) return
      for (const x of made.slice(from)) {
        const c = x.kind === 'videos' ? v.videos.find((y) => y.id === x.id) : undefined
        if (!c) continue
        if (x.m.rating !== undefined) c.rating = x.m.rating
        if (x.m.flag !== undefined) c.flag = x.m.flag
      }
      videos = v
      videosError = null
      if (vset && !v.sets.some((x) => x.id === vset)) vset = null
      const k = keepId ? vlist.findIndex((x) => x.id === keepId) : -1
      vcursor = k >= 0 ? k : Math.min(vcursor, Math.max(0, vlist.length - 1))
      if (kind === 'videos') writeHash()
    } catch (e) {
      if (current?.id === store) videosError = (e as Error).message
    } finally {
      fetchEnd()
    }
  }

  /** Open a video set, or All videos. From the left rail it starts at the
   *  top, the newest clip (per goodlux: All videos must open on the
   *  latest); from a clip's own panel it stays on that clip. */
  function openVideos(s: string | null, top = false) {
    const keep = top ? null : (vhere?.id ?? null)
    kind = 'videos'
    vset = s
    playing = false
    const k = keep ? vlist.findIndex((x) => x.id === keep) : -1
    vcursor = k >= 0 ? k : 0
    writeHash()
  }

  function vmove(to: number) {
    if (!vlist.length) return
    vcursor = Math.max(0, Math.min(vlist.length - 1, to))
    // The next clip plays, even if the last one was paused.
    paused = false
    writeHash()
  }

  /** Stars and flags on a clip, the same keys as on a photo (per goodlux). The clip changes at
   *  once; the server's queue saves it to
   *  Pan, which takes them on any media. */
  function vapply(m: { rating?: number; flag?: number }, advance: boolean) {
    const v = vhere
    if (!v || !current) return
    if (m.rating !== undefined) v.rating = m.rating
    if (m.flag !== undefined) v.flag = m.flag
    remember('videos', v.id, m)
    toast = { kind: m.flag !== undefined ? 'flag' : 'rating', rating: v.rating, flag: v.flag, n: (toast?.n ?? 0) + 1 }
    mark(current.id, [v.id], m).then(
      (r) => {
        markError = null
        if (health) health = { ...health, queue: r.queue }
      },
      (e) => (markError = `not saved: ${(e as Error).message}`),
    )
    if (advance) vmove(vcursor + 1)
  }
  function vStepRating(up: boolean) {
    const r = vhere?.rating ?? 0
    vapply({ rating: r === 0 ? (up ? 4 : 3) : Math.max(1, Math.min(5, r + (up ? 1 : -1))) }, false)
  }
  function vStepFlag(toPick: boolean) {
    const f = vhere?.flag ?? 0
    vapply({ flag: toPick ? (f < 0 ? 0 : 1) : f > 0 ? 0 : -1 }, false)
  }

  /** The find box: one photo by id, full size in All photos, or one clip
   *  in All videos. A filter that hides it is said, not silently obeyed. */
  async function findPhoto(id: string) {
    kind = 'photos'
    playing = false
    mode = 'loupe'
    if (set !== null || !loaded?.ids.includes(id)) {
      set = null
      loaded = null
      await loadImages(id)
    } else {
      place(id, null)
    }
    if (images && images.ids[cursor] !== id) say(`${id} is hidden by the filter above`)
  }
  function findVideo(id: string) {
    kind = 'videos'
    vset = null
    playing = false
    const k = vlist.findIndex((x) => x.id === id)
    if (k >= 0) vcursor = k
    writeHash()
  }

  /** From a photo to a clip made from it, in All videos, ready to play. */
  function openClip(id: string) {
    const k = videos ? videos.videos.findIndex((v) => v.id === id) : -1
    if (k < 0) return
    kind = 'videos'
    vset = null
    vcursor = k
    paused = false
    playing = true
    writeHash()
  }

  /** From a clip to the still it was made from, in All photos. */
  function openStill(id: string) {
    kind = 'photos'
    playing = false
    mode = 'loupe'
    if (set === null && images?.ids.includes(id)) {
      place(id, null)
      return
    }
    set = null
    loaded = null
    loadImages(id)
  }

  /** Ask until the store's index is ready, then keep asking, more slowly,
   *  so a rebuild pan-ui does in the background shows up here too. */
  async function pollIndex(store: string, wantId: string | null = null) {
    let next = 1500
    try {
      const ix = await getIndex(store)
      if (current?.id !== store) return
      const changed = ix.built !== index?.built
      index = ix
      if (ix.ready && (changed || !images)) {
        if (set && !ix.sets?.some((x) => x.id === set)) set = null
        await loadImages(wantId ?? images?.ids[cursor] ?? null)
      }
      next = ix.ready && !ix.building ? 30000 : 1500
      if (next === 30000) loadVideos(store)
    } catch (e) {
      if (current?.id === store) index = { store, ready: false, building: false, error: (e as Error).message }
      next = 5000
    }
    if (current?.id === store) indexTimer = setTimeout(() => pollIndex(store), next)
  }

  let loadSeq = 0
  /** Load the open set's columns and put the cursor on keepId; if the set
   *  does not hold it, on the image nearest keepT in time. */
  async function loadImages(keepId: string | null = null, keepT: number | null = null) {
    if (!current) return
    if (everyone) return loadEveryone(keepId)
    const store = current.id
    const seq = ++loadSeq
    const from = fetchBegin()
    try {
      const q = query
      if (q) searching = true
      const im = q ? await search(store, q, set) : newestFirst(await getImages(store, set))
      if (seq !== loadSeq) return
      loaded = relay(im, from)
      imagesError = null
      place(keepId, keepT)
    } catch (e) {
      if (seq === loadSeq) imagesError = (e as Error).message
    } finally {
      if (seq === loadSeq) searching = false
      fetchEnd()
    }
  }

  /** Open the everyone view, or go back to the familiar's own store. */
  function toggleEveryone() {
    if (everyone) {
      const s = stores.find((x) => x.id === who.id)
      if (s) openStore(s)
      else {
        everyone = false
        current = null
        loaded = null
        index = null
      }
      return
    }
    clearTimeout(indexTimer)
    everyone = true
    current = EVERYONE
    setOpenStore(null)
    query = null
    set = null
    kind = 'photos'
    videos = null
    videosError = null
    playing = false
    loaded = null
    imagesError = null
    cursor = 0
    mode = 'grid'
    index = { store: EVERYONE.id, ready: false, building: true, error: null }
    loadEveryone()
  }

  /** Ask for everyone's pictures since the chosen time, leave out the
   *  hidden stores, and ask again while some stores are still being read. */
  async function loadEveryone(keepId: string | null = null) {
    clearTimeout(indexTimer)
    const seq = ++loadSeq
    const from = fetchBegin()
    const t = since ? Math.floor(new Date(since).getTime() / 1000) : null
    try {
      const all = await getEveryone(Number.isFinite(t) ? t : null)
      if (seq !== loadSeq || !everyone) return
      everyoneAll = all
      const keep = all.stores.map((st) => !hidden.includes(st))
      const pick: number[] = []
      for (let i = 0; i < all.ids.length; i++) if (keep[all.si[i]]) pick.push(i)
      const byId = new Map<string, string>()
      for (const i of pick) byId.set(all.ids[i], all.stores[all.si[i]])
      setStoresById(byId)
      const im: Images = {
        store: EVERYONE.id,
        set: null,
        built: all.built,
        ids: pick.map((i) => all.ids[i]),
        t: pick.map((i) => all.t[i]),
        rating: pick.map((i) => all.rating[i]),
        flag: pick.map((i) => all.flag[i]),
        si: pick.map((i) => all.si[i]),
        stores: all.stores,
      }
      loaded = relay(newestFirst(im), from)
      imagesError = null
      index = { store: EVERYONE.id, ready: true, building: all.waiting.length > 0, error: null, count: im.ids.length, sets: [] }
      place(keepId ?? null, null)
      if (all.waiting.length) indexTimer = setTimeout(() => everyone && loadEveryone(images?.ids[cursor] ?? null), 3000)
    } catch (e) {
      if (seq === loadSeq) imagesError = (e as Error).message
    } finally {
      fetchEnd()
    }
  }

  /** From the everyone view, a set opens in the store of the picture
   *  under the cursor, the only store its sets belong to. */
  function openSetOf(id: string | null) {
    const at = images?.ids[cursor]
    const st = at ? stores.find((x) => x.id === where(at)) : undefined
    if (st) openStore(st, id, at ?? null)
  }

  function setSince(v: string) {
    since = v
    localStorage.setItem(SINCE_KEY, v)
    loaded = null
    loadEveryone()
  }

  function toggleHidden(store: string) {
    hidden = hidden.includes(store) ? hidden.filter((x) => x !== store) : [...hidden, store]
    localStorage.setItem(HIDDEN_KEY, JSON.stringify(hidden))
    loadEveryone(images?.ids[cursor] ?? null)
  }

  /** Show a search's hits, nearest first, from the top. */
  function runSearch(q: SearchQuery) {
    if (!current || kind !== 'photos') return
    query = q
    loaded = null
    mode = 'grid'
    loadImages()
  }

  /** Back to the set, on the image the cursor was on. */
  function clearSearch() {
    if (!query) return
    const keepId = images?.ids[cursor] ?? null
    query = null
    loaded = null
    loadImages(keepId)
  }

  /** Put the cursor on keepId if it is shown, else on the shown image
   *  nearest keepT in time. */
  function place(keepId: string | null, keepT: number | null) {
    if (!images) return
    const k = keepId ? images.ids.indexOf(keepId) : -1
    cursor = k >= 0 ? k : keepT != null ? nearest(images.t, keepT) : 0
    writeHash()
  }

  /** Change the filter and stay with the image, or the nearest one shown. */
  function setFilter(f: Filter) {
    const keepId = images?.ids[cursor] ?? null
    const keepT = images?.t[cursor] ?? null
    filter = f
    writeFilter(f)
    place(keepId, keepT)
  }

  /** pand sends a set oldest first; the newest images are what you come to
   *  see, so they go at the top. Every column is turned round together. */
  function newestFirst(im: Images): Images {
    return { ...im, ids: im.ids.reverse(), t: im.t.reverse(), rating: im.rating.reverse(), flag: im.flag.reverse(), si: im.si?.reverse() }
  }

  /** Index of the time in a newest-first column closest to t. */
  function nearest(ts: number[], t: number): number {
    let lo = 0,
      hi = ts.length - 1
    if (hi < 0) return 0
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if (ts[mid] > t) lo = mid + 1
      else hi = mid
    }
    return lo > 0 && ts[lo - 1] - t <= t - ts[lo] ? lo - 1 : lo
  }

  /** Open a set and stay with the image under the cursor: on it, if the set
   *  holds it (as "everything" always does), or on the set's image nearest
   *  to it in time. The view, grid or full size, stays as it was. */
  function openSet(s: string | null) {
    if (kind === 'videos') {
      kind = 'photos'
      playing = false
    }
    const keepId = images?.ids[cursor] ?? null
    const keepT = query ? null : (images?.t[cursor] ?? null)
    set = s
    query = null
    loaded = null
    loadImages(keepId, keepT)
  }

  function move(to: number) {
    if (!images || !images.ids.length) return
    const k = Math.max(0, Math.min(images.ids.length - 1, to))
    dir = k >= cursor ? 1 : -1
    cursor = k
    writeHash()
  }

  /** Somewhere else in the set, at random: directed browsing only ever
   *  shows the newest work, and this brings the rest back into view. Only
   *  images the filter lets through; never the one already up. */
  function jump() {
    const n = images?.ids.length ?? 0
    if (n < 2) return
    const here = images!.ids[cursor]
    if (here && jumpedFrom.at(-1) !== here) jumpedFrom = [...jumpedFrom, here].slice(-200)
    const k = Math.floor(Math.random() * (n - 1))
    move(k >= cursor ? k + 1 : k)
  }

  // The images R left, latest last. Shift-R walks back through them, so
  // something glimpsed one R ago is not gone. Kept by id: a mark or a new
  // filter can move an image in the list, and one no longer shown is
  // stepped over.
  let notice = $state<string | null>(null)
  let noticeTimer: ReturnType<typeof setTimeout> | undefined
  /** A word in the top bar for a moment. */
  function say(msg: string) {
    notice = msg
    clearTimeout(noticeTimer)
    noticeTimer = setTimeout(() => (notice = null), 6000)
  }

  let jumpedFrom: string[] = []
  function jumpBack() {
    if (!images) return
    while (jumpedFrom.length) {
      const id = jumpedFrom[jumpedFrom.length - 1]
      jumpedFrom = jumpedFrom.slice(0, -1)
      const k = images.ids.indexOf(id)
      if (k >= 0 && k !== cursor) return move(k)
    }
    say('no random jump to go back to')
  }

  /** The marks of the image under the cursor, from the whole set. */
  function marksHere() {
    if (!images || !loaded) return null
    const j = images.src ? images.src[cursor] : cursor
    return { rating: loaded.rating[j] ?? 0, flag: loaded.flag[j] ?? 0 }
  }

  /** , and . step the flag: , toward pick, . toward reject, through no
   *  flag on the way. P X U stay for Lightroom hands; these sit together,
   *  so flagging needs no looking down (per goodlux). */
  function stepFlag(toPick: boolean) {
    const m = marksHere()
    if (!m) return
    apply({ flag: toPick ? (m.flag < 0 ? 0 : 1) : m.flag > 0 ? 0 : -1 }, false)
  }

  /** Shift-Up and Shift-Down step the stars, with 3 as average. Most
   *  images are average or liked, so each is one press from unrated:
   *  Shift-Down gives 3, Shift-Up 4. Then one star at a time between 1
   *  and 5, so 2 and 5 are two presses and 1 is three. Back to unrated
   *  is 0 (per goodlux). */
  function stepRating(up: boolean) {
    const m = marksHere()
    if (!m) return
    const r = m.rating === 0 ? (up ? 4 : 3) : Math.max(1, Math.min(5, m.rating + (up ? 1 : -1)))
    apply({ rating: r }, false)
  }

  let toast = $state<{ kind: 'rating' | 'flag'; rating: number; flag: number; n: number } | null>(null)

  /** Change the image's column at once; the server queues it for Pan. */
  function apply(m: { rating?: number; flag?: number }, advance: boolean) {
    if (!images || !loaded || !current) return
    const i = cursor
    const id = images.ids[i]
    if (!id) return
    // Written to the whole set; the filter then decides whether it stays.
    const j = images.src ? images.src[i] : i
    let { rating, flag } = loaded
    if (m.rating !== undefined && rating[j] !== m.rating) {
      rating = rating.slice()
      rating[j] = m.rating
    }
    if (m.flag !== undefined && flag[j] !== m.flag) {
      flag = flag.slice()
      flag[j] = m.flag
    }
    loaded = { ...loaded, rating, flag }
    remember('photos', id, m)
    toast = { kind: m.flag !== undefined ? 'flag' : 'rating', rating: rating[j], flag: flag[j], n: (toast?.n ?? 0) + 1 }
    mark(storeOf(id) ?? current.id, [id], m).then(
      (r) => {
        markError = null
        if (health) health = { ...health, queue: r.queue }
      },
      (e) => (markError = `not saved: ${(e as Error).message}`),
    )
    // If the mark took the image out of the filter, the next one has
    // already slid into its place; stepping on would skip it.
    if (images.ids[i] !== id) move(i)
    else if (advance) move(i + 1)
  }

  function onkey(e: KeyboardEvent) {
    const t = e.target as HTMLElement
    if (t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA') return
    // Another section is on screen: nothing here may mark an image that is
    // not even showing.
    if (!active) return
    if (e.metaKey || e.ctrlKey || e.altKey) return
    if (e.key === 'Tab') {
      e.preventDefault()
      togglePanels(e.shiftKey)
      return
    }
    if (kind === 'videos') {
      const vdigit = e.code.match(/^(?:Digit|Numpad)([0-5])$/)
      const adv = e.shiftKey
      let done = true
      if (vdigit) vapply({ rating: Number(vdigit[1]) }, adv)
      else if (e.code === 'KeyP') vapply({ flag: 1 }, adv)
      else if (e.code === 'KeyX') vapply({ flag: -1 }, adv)
      else if (e.code === 'KeyU') vapply({ flag: 0 }, adv)
      else if (e.key === 'ArrowUp' && adv) vStepRating(true)
      else if (e.key === 'ArrowDown' && adv) vStepRating(false)
      else if (e.code === 'Comma') vStepFlag(true)
      else if (e.code === 'Period') vStepFlag(false)
      else if (e.key === 'ArrowRight') vmove(vcursor + 1)
      else if (e.key === 'ArrowLeft') vmove(vcursor - 1)
      else if (e.key === 'ArrowDown') vmove(vcursor + (playing ? 1 : vcols))
      else if (e.key === 'ArrowUp') vmove(vcursor - (playing ? 1 : vcols))
      else if (e.key === 'Home') vmove(0)
      else if (e.key === 'End') vmove(Infinity)
      else if (e.key === ' ' && playing) paused = !paused
      else if (e.key === 'Enter' || e.key === ' ') (playing = !playing), (paused = false)
      else if (e.key === 'Escape' || e.code === 'KeyG') playing = false
      else if (e.code === 'KeyT') adv ? setText(text.on ? { colour: !text.colour } : { on: true, colour: true }) : setText({ on: !text.on })
      else if (e.key === '=' || e.key === '+') setSize(size + 40)
      else if (e.key === '-' || e.key === '_') setSize(size - 40)
      else done = false
      if (done) e.preventDefault()
      return
    }
    const adv = e.shiftKey
    const digit = e.code.match(/^(?:Digit|Numpad)([0-5])$/)
    let handled = true
    if (digit) apply({ rating: Number(digit[1]) }, adv)
    else if (e.code === 'KeyP') apply({ flag: 1 }, adv)
    else if (e.code === 'KeyX') apply({ flag: -1 }, adv)
    else if (e.code === 'KeyU') apply({ flag: 0 }, adv)
    else if (e.key === 'ArrowRight') move(cursor + 1)
    else if (e.key === 'ArrowLeft') move(cursor - 1)
    else if (e.key === 'ArrowUp' && adv) stepRating(true)
    else if (e.key === 'ArrowDown' && adv) stepRating(false)
    else if (e.code === 'Comma') stepFlag(true)
    else if (e.code === 'Period') stepFlag(false)
    else if (e.key === 'ArrowDown') move(cursor + (mode === 'grid' ? cols : 1))
    else if (e.key === 'ArrowUp') move(cursor - (mode === 'grid' ? cols : 1))
    // \ is R for the right hand, by the arrows (per goodlux).
    else if (e.code === 'KeyR' || e.code === 'Backslash') adv ? jumpBack() : jump()
    else if (e.key === 'Home') move(0)
    else if (e.key === 'End') move(Infinity)
    else if (e.key === 'PageDown' && mode === 'grid') move(cursor + cols * 4)
    else if (e.key === 'PageUp' && mode === 'grid') move(cursor - cols * 4)
    else if (e.key === 'Enter' || e.key === ' ') mode = mode === 'grid' ? 'loupe' : 'grid'
    else if (e.code === 'KeyE') mode = 'loupe'
    else if (e.code === 'KeyL' && !adv && images?.ids[cursor]) runSearch({ like: images.ids[cursor] })
    else if (e.code === 'KeyS' && !adv) toggleSeg()
    else if (e.code === 'KeyO' && !adv) togglePose()
    // Shift-T: the words' colours on or off, turning the overlay on if needed.
    else if (e.code === 'KeyT') adv ? setText(text.on ? { colour: !text.colour } : { on: true, colour: true }) : setText({ on: !text.on })
    else if (e.key === 'Escape' || e.code === 'KeyG') mode = 'grid'
    else if (e.key === '=' || e.key === '+') setSize(size + 40)
    else if (e.key === '-' || e.key === '_') setSize(size - 40)
    else handled = false
    if (handled) e.preventDefault()
  }

  $effect(() => {
    const st = current?.id
    const id = kind === 'photos' && images ? images.ids[cursor] : undefined
    regionsError = null
    if (!seg || !st || !id) {
      regions = null
      return
    }
    const hit = regionCache.get(id)
    if (hit) {
      regions = hit
      return
    }
    regions = null
    regionsLoading = true
    const t = setTimeout(() => {
      getRegions(storeOf(id) ?? st, id).then(
        (r) => {
          regionCache.set(id, r)
          if (regionCache.size > 200) regionCache.delete(regionCache.keys().next().value!)
          if (images?.ids[cursor] === id) {
            regions = r
            regionsLoading = false
          }
        },
        (e) => {
          if (images?.ids[cursor] === id) {
            regionsError = (e as Error).message
            regionsLoading = false
          }
        },
      )
    }, 120)
    return () => clearTimeout(t)
  })

  const tally = $derived.by(() => {
    const images = loaded
    if (!images) return null
    let picked = 0,
      rejected = 0,
      rated = 0
    for (let i = 0; i < images.ids.length; i++) {
      if (images.flag[i] > 0) picked++
      else if (images.flag[i] < 0) rejected++
      if (images.rating[i] > 0) rated++
    }
    return { picked, rejected, rated }
  })

  const queue = $derived(health?.queue)

  // Follow the familiar chosen in the shell's sidebar. One with no Pan store
  // leaves the stage empty, with a line saying so.
  let storesReady = $state(false)
  $effect(() => {
    const id = who.id
    if (!storesReady) return
    untrack(() => {
      if (current?.id === id) return
      const s = stores.find((x) => x.id === id)
      if (s) openStore(s)
      else {
        clearTimeout(indexTimer)
        current = null
        setOpenStore(null)
        index = null
        loaded = null
        videos = null
      }
    })
  })

  onMount(() => {
    const poll = async () => {
      try {
        health = await getHealth()
      } catch (e) {
        health = { pand: null, pand_url: '', error: (e as Error).message, queue: { pending: 0, saved: 0, last_error: null } }
      }
    }
    poll()
    const iv = setInterval(poll, 2000)
    ;(async () => {
      try {
        stores = await getStores()
      } catch (e) {
        storesError = (e as Error).message
        return
      }
      const [s, t, i] = readHash()
      const want = stores.find((x) => x.id === (s ?? who.id))
      if (want) openStore(want, want.id === s ? t : null, want.id === s ? i : null)
      storesReady = true
    })()
    return () => {
      clearInterval(iv)
      clearTimeout(indexTimer)
    }
  })
</script>

<svelte:window onkeydown={onkey} />

<div
  class="page"
  class:no-left={!sides.left}
  class:no-right={!sides.right}
  class:no-film={!filmShown}
  class:film-edge={filmEdge}
>
  <header class="top">
    {#if current}
      {#if kind === 'videos'}
        <span class="setname">{vset ?? 'All videos'}</span>
        {#if vset}<Copy text={vset} type="VideoSet" />{/if}
      {:else}
        <span class="setname">{everyone ? 'everyone' : (set ?? 'All photos')}</span>
        {#if set}<Copy text={set} type="ImageSet" store={current.id} />{/if}
      {/if}
    {/if}
    {#if kind === 'videos'}
      <span class="meta">{count(vlist.length ? vcursor + 1 : 0)} / {count(vlist.length)} videos</span>
    {:else if images}
      <span class="meta">
        {count(images.ids.length ? cursor + 1 : 0)} / {count(images.ids.length)}
        {#if images.src && loaded}(filtered from {count(loaded.ids.length)}){/if}
        {#if tally}
          · {count(tally.picked)} picked · {count(tally.rejected)} rejected · {count(tally.rated)} rated
        {/if}
      </span>
    {/if}
    <span class="save" class:warn={notice || markError || queue?.last_error}>
      {#if notice}
        {notice}
      {:else if markError}
        {markError}
      {:else if queue?.last_error}
        {queue.pending} waiting to save · {queue.last_error}
      {:else if queue?.pending}
        saving {queue.pending} to Pan…
      {:else if queue}
        saved
      {/if}
    </span>
    <button
      class="segbtn"
      class:on={everyone}
      onclick={toggleEveryone}
      title={everyone ? "back to one familiar's store" : "every store's pictures in one timeline"}
    >everyone</button>
    <!-- Always here, so it is never hunted for: not in a panel that moves
         with the image's text or hides with the panel (per goodlux). -->
    <button
      class="segbtn"
      class:on={seg && kind === 'photos'}
      disabled={kind !== 'photos'}
      onclick={toggleSeg}
      title={kind === 'photos' ? `SAM 3's regions over the full-size image: ${seg ? 'on' : 'off'} (S)` : 'SAM 3 regions are for photos'}
    >SAM 3 overlay</button>
    <button
      class="segbtn"
      class:on={pose && kind === 'photos'}
      disabled={kind !== 'photos'}
      onclick={togglePose}
      title={kind === 'photos' ? `the pose stage's skeletons over the full-size image: ${pose ? 'on' : 'off'} (O)` : 'the pose overlay is for photos'}
    >pose overlay</button>
    <button
      class="segbtn"
      class:on={text.on}
      onclick={() => setText({ on: !text.on })}
      title={`${kind === 'photos' ? 'the render request and the caption, over the full-size image' : 'the render prompt and the description, over the clip while it plays'}: ${text.on ? 'on' : 'off'} (T; Shift-T colours nouns, verbs and adjectives)`}
    >text overlay</button>
    <input
      class="textdial"
      type="range"
      min="0.15"
      max="1"
      step="0.05"
      value={text.opacity}
      oninput={(e) => setText({ opacity: Number(e.currentTarget.value) })}
      onchange={(e) => e.currentTarget.blur()}
      title="how strongly the text overlay shows: {Math.round(text.opacity * 100)}%"
      aria-label="text overlay strength"
    />
  </header>

    <Edge side="left" />
    <div class="left slot">
      {#if everyone}
        <EveryoneRail stores={everyoneCounts} {hidden} waiting={everyoneAll?.waiting ?? []} {since} onsince={setSince} ontoggle={toggleHidden} />
      {:else}
        <LeftRail {current} {index} {set} {health} onset={openSet} {kind} {videos} {videosError} {vset} onvset={(s) => openVideos(s, true)} onfindphoto={findPhoto} onfindvideo={findVideo} />
      {/if}
    </div>

    <main>
      {#if storesReady && !current && who.id}
        <p class="state">{who.id.split('/')[1]} has no Pan store.</p>
      {/if}
      {#if current && !everyone && kind === 'photos' && (loaded || query)}
        <SearchBar {query} {set} found={query && loaded ? loaded.ids.length : null} unlisted={query && loaded ? ((loaded as Found).unlisted ?? 0) : 0} busy={searching} onsearch={runSearch} onclear={clearSearch} />
      {/if}
      {#if loaded && kind === 'photos'}
        <FilterBar {filter} shown={images?.ids.length ?? 0} total={loaded.ids.length} onchange={setFilter} />
      {/if}
      <div class="stage">
      {#if kind === 'videos'}
        {#if videosError}
          <p class="state warn">{videosError}</p>
        {:else if !videos}
          <p class="state">asking pand for videos…</p>
        {:else if !vlist.length}
          <p class="state">{vset ? 'no videos in this set' : 'no videos in this store'}</p>
        {:else if playing && vhere}
          <VideoPlayer video={vhere} bind:paused onclose={() => (playing = false)} textOpacity={text.on ? text.opacity : null} textColour={text.colour} />
        {:else}
          <VideoGrid videos={vlist} cursor={vcursor} {size} bind:cols={vcols} onpick={vmove} onopen={(i) => (vmove(i), (playing = true))} />
        {/if}
      {:else if storesError}
        <p class="state warn">Could not list stores: {storesError}</p>
      {:else if imagesError}
        <p class="state warn">{imagesError}</p>
      {:else if images && images.ids.length === 0}
        <p class="state">{query && !loaded?.ids.length ? 'nothing found' : images.src ? 'no image in this set passes the filter' : 'no images'}</p>
      {:else if images}
        {#if mode === 'grid'}
          <Grid {images} {cursor} {size} bind:cols onpick={move} onopen={(i) => (move(i), (mode = 'loupe'))} />
        {:else}
          <Loupe {images} {cursor} {dir} onclose={() => (mode = 'grid')} regions={seg ? regions : null} {segHover} {segOnly} textOpacity={text.on ? text.opacity : null} textColour={text.colour} poseStore={pose && images ? storeOf(images.ids[cursor]) : null} onseghover={(l) => (segHover = l)} onsegsolo={(l) => (segOnly = l)} />
        {/if}
      {:else if current}
        <p class="state">reading {current.name}…</p>
      {/if}
      {#if toast}<MarkToast {...toast} />{/if}
      </div>
    </main>

    <div class="right">
      {#if kind === 'videos'}
        <VideoInfo video={vhere} sets={videos?.sets ?? []} {vset} onvset={openVideos} onstill={openStill} />
      {:else}
        <Inspector store={images && images.ids[cursor] ? storeOf(images.ids[cursor]) : (current?.id ?? null)} {images} {cursor} {set} onset={everyone ? openSetOf : openSet} clips={clipsHere} onclip={openClip}>
          {#snippet extra()}
            <SegPanel
              on={seg}
              {regions}
              loading={regionsLoading}
              error={regionsError}
              only={segOnly}
              busy={SEG_BUSY}
              onhover={(l) => (segHover = l)}
              onsolo={(l) => (segOnly = l)}
            />
          {/snippet}
        </Inspector>
      {/if}
    </div>
    <Edge side="right" />

    {#if filmEdge}
      <div class="film">
        {#if filmShown && kind === 'videos'}<Filmstrip images={vstrip} cursor={vcursor} onpick={vmove} />
        {:else if filmShown && images}<Filmstrip {images} {cursor} onpick={move} />{/if}
      </div>
      <button class="edge edge-bottom" onclick={() => setPanels({ [filmKey]: !filmOn })} title="{filmOn ? 'hide' : 'show'} the filmstrip (Shift+Tab: all panels)">
        {filmOn ? '▾' : '▴'}
      </button>
    {/if}
</div>

<style>
  /* The five columns every section shares (shared/base.css), and below
     them the filmstrip, which only Pan has. */
  .page {
    --left: var(--left-w);
    --right: 28rem;
    --film: 112px;
    --edge: var(--edge-w);
    display: grid;
    grid-template-columns: var(--edge) var(--left) 1fr var(--right) var(--edge);
    grid-template-rows: auto 1fr var(--film) 0;
    height: 100%;
  }
  .page.no-left { --left: 0px; }
  .page.no-right { --right: 0px; }
  .page.no-film { --film: 0px; }
  .page.film-edge { grid-template-rows: auto 1fr var(--film) var(--edge); }
  .top {
    grid-column: 1 / -1;
    display: flex;
    align-items: baseline;
    gap: 0.9rem;
    padding: 0.45rem 0.9rem;
    border-bottom: 1px solid var(--rule-strong);
    white-space: nowrap;
    overflow: hidden;
  }
  .setname { font-size: 0.78rem; overflow: hidden; text-overflow: ellipsis; min-width: 0; flex-shrink: 1; }
  .meta { font-size: 0.75rem; color: var(--ink-soft); }
  .segbtn { font-size: 0.72rem; padding: 0.12rem 0.5rem; white-space: nowrap; }
  .textdial { width: 4.5rem; align-self: center; margin-left: -0.5rem; accent-color: #4dff88; }
  .segbtn.on { background: var(--sel); color: var(--sel-ink); border-color: var(--ink-soft); }
  .save { flex: 1; text-align: right; font-size: 0.75rem; color: var(--ink-faint); overflow: hidden; text-overflow: ellipsis; }

  .left { grid-column: 2; grid-row: 2 / 4; min-height: 0; overflow: hidden; }
  main { grid-column: 3; grid-row: 2; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--stage); }
  .stage { position: relative; flex: 1; min-height: 0; }
  .right { grid-column: 4; grid-row: 2 / 4; min-height: 0; overflow: hidden; }
  .film { grid-column: 3; grid-row: 3; position: relative; min-width: 0; overflow: hidden; }

  /* The bottom strip, styled as the shared side strips are. */
  .edge-bottom {
    border: 0;
    padding: 0;
    background: var(--paper-tint);
    color: var(--ink-faint);
    font-size: 0.6rem;
    line-height: 1;
  }
  .edge-bottom:hover:not(:disabled) { background: var(--rule); color: var(--ink); }
  .edge-bottom { grid-column: 2 / 5; grid-row: 4; border-top: 1px solid var(--rule); }

  .state { padding: 2rem; color: var(--stage-soft); }
  .warn { color: var(--warn); }
  .state.warn { white-space: pre-wrap; }
</style>
