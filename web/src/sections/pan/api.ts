// Everything the page asks for, and the shapes it comes back in. One place,
// so a field the server renames breaks here, loudly, and not in a corner of
// a component.

export interface Store {
  id: string
  name: string
  root: string
  is_default: boolean
  /** null when pand's health could not be read: not the same as zero. */
  images: number | null
  captions: number | null
  embeddings: number | null
}

export interface SetInfo {
  id: string
  count: number
  /** Unix seconds of the set's oldest and newest image. */
  first: number
  last: number
}

export interface IndexState {
  store: string
  ready: boolean
  building: boolean
  error: string | null
  built?: string
  count?: number
  undated?: number
  first?: number | null
  last?: number | null
  sets?: SetInfo[]
}

/** Columns, in time order, oldest first as pand sends them (the page turns them round). Index i is one image across all four. */
export interface Images {
  store: string
  set: string | null
  built: string
  ids: string[]
  t: number[]
  rating: number[]
  /** 1 picked, 0 none, -1 rejected. */
  flag: number[]
  /** Everyone's view only: each image's store, as a position in `stores`. */
  si?: number[]
  stores?: string[]
}

/** Every store's images in one timeline (the everyone view). */
export interface Everyone extends Images {
  si: number[]
  stores: string[]
  since: number | null
  until: number | null
  /** Stores whose listing is still being read; ask again to bring them in. */
  waiting: string[]
}

export interface QueueStatus {
  pending: number
  saved: number
  last_error: string | null
}

export interface Health {
  pand: { ok: boolean; version: string; uptime_secs: number } | null
  pand_url: string
  error?: string
  queue: QueueStatus
  /** Who pand takes this server's caller to be: an agent IRI, or, once a
   *  service acts for someone, {agent, actor} as Syrinx already answers. */
  caller?: string | { agent?: string | null; actor?: string | null } | null
  /** Why no owner token is sent, as git-lex said it; null when one is. */
  identity_note?: string | null
}

export interface Facts {
  id: string
  store: string
  facts: Record<string, string[]>
}

async function json<T>(url: string, init?: RequestInit): Promise<T> {
  const r = await fetch(url, init)
  if (!r.ok) throw new Error(await r.text())
  return r.json()
}

export const getHealth = () => json<Health>('/api/pan/health')
export const getStores = () => json<Store[]>('/api/pan/stores')
export const getIndex = (store: string) => json<IndexState>(`/api/pan/stores/${store}/index`)
export const getEveryone = (since: number | null, until: number | null) => {
  const q = new URLSearchParams()
  if (since != null) q.set('since', String(since))
  if (until != null) q.set('until', String(until))
  const qs = q.toString()
  return json<Everyone>(`/api/pan/everyone${qs ? `?${qs}` : ''}`)
}
export const getImages = (store: string, set: string | null) =>
  json<Images>(`/api/pan/stores/${store}/images${set ? `?set=${encodeURIComponent(set)}` : ''}`)
/** The store the Pan section has open. An id can live in more than one store
 *  (an export keeps the ids it copies), and pand refuses a bare id held in
 *  two, so every media address names the store when it is known. */
let openStore: string | null = null
export function setOpenStore(store: string | null) {
  openStore = store
  storeById = null
}
/** In the everyone view no one store is open: each image's store comes
 *  from this map, which the view fills from the listing. */
let storeById: Map<string, string> | null = null
export function setStoresById(m: Map<string, string> | null) {
  storeById = m
}
/** The store an image is shown from: its own in the everyone view, else
 *  the open one. */
export const where = (id: string): string | null => storeById?.get(id) ?? openStore
const inStore = (store: string | null) => (store ? `?store=${encodeURIComponent(store)}` : '')

export const getFacts = (id: string, store: string | null = where(id)) => json<Facts>(`/api/pan/facts/${id}${inStore(store)}`)
/** An image's facts, asked for once however many parts of the page want
 *  them: the panel and the text overlay show the same image. A failed
 *  answer is not kept. */
const factsMemo = new Map<string, Promise<Facts>>()
export function factsOf(id: string, store: string | null = where(id)): Promise<Facts> {
  const key = `${store ?? ''}/${id}`
  let p = factsMemo.get(key)
  if (!p) {
    p = getFacts(id, store)
    if (factsMemo.size > 500) factsMemo.clear()
    factsMemo.set(key, p)
    p.catch(() => factsMemo.get(key) === p && factsMemo.delete(key))
  }
  return p
}
/** A search: words, or an image of the store whose own vector is the query. */
export type SearchQuery = { text: string } | { like: string }
/** A search's hits, nearest first, in the columns a set comes in. */
export interface Found extends Images {
  scores: number[]
  /** Hits the listing does not hold yet (no date), left out. */
  unlisted: number
}
export const search = (store: string, q: SearchQuery, set: string | null) =>
  json<Found>(`/api/pan/stores/${store}/search`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...q, set }),
  })
/** The sets of the store that hold this image, newest set first. */
export const getSetsOf = (store: string, id: string) =>
  json<{ id: string; sets: SetInfo[] }>(`/api/pan/stores/${store}/sets-of/${id}`)
export const rebuild = (store: string) => json<{ ok: boolean }>(`/api/pan/stores/${store}/rebuild`, { method: 'POST' })

export function mark(store: string, ids: string[], m: { rating?: number; flag?: number }) {
  return json<{ ok: boolean; queue: QueueStatus }>(`/api/pan/stores/${store}/marks`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ids, ...m }),
  })
}

/** What SAM 3 found in one image (pand's segment stage), in image pixels. */
export interface Region {
  id: string
  label: string
  score: number | null
  bbox: [number, number, number, number] | null
  polygon: [number, number][]
}
export interface Regions {
  id: string
  width: number | null
  height: number | null
  segmented: boolean
  model: string | null
  produced: string | null
  asked: string[]
  min_confidence: number | null
  regions: Region[]
}
/** Whether pand holds this id as a photo in this store. pand answers 404 for
 *  an id it does not know, and names the store of one it does. */
export async function hasPhoto(store: string, id: string): Promise<boolean> {
  const r = await fetch(`/api/pan/facts/${id}${inStore(store)}`)
  if (r.status === 404) return false
  if (!r.ok) {
    // A server not yet restarted wraps pand's 404 in a 502; read either.
    const body = await r.text()
    if (body.includes('404')) return false
    throw new Error(`facts ${id}: ${r.status}`)
  }
  const f = (await r.json()) as Facts
  return f.store === store && f.id.startsWith('<pan/Image/')
}

/** The media id in whatever was pasted: a bare id, a Pan address
 *  (<pan/Image/x>, https://subtexture.org/pan/Video/x) or a file name
 *  (20261115-040537-g666mkzw.png). Pan's ids are short lowercase letters and
 *  digits, and a file name ends with one. */
export function mediaIdIn(text: string): string | null {
  let t = text.trim().replace(/^<+|>+$/g, '')
  t = t.split(/[/\\]/).pop() ?? ''
  t = t.replace(/\.[A-Za-z0-9]{2,5}$/, '')
  t = t.split('-').pop() ?? ''
  return /^[a-z0-9]{6,12}$/.test(t) ? t : null
}

/** The caller as one short line: "4d243730", or "4d243730 via subtexture-ui"
 *  when a service acts for them; null when unknown. Either shape. */
export function callerLine(c: Health['caller']): string | null {
  if (!c) return null
  const agent = typeof c === 'string' ? c : c.agent
  const actor = typeof c === 'string' ? null : c.actor
  if (!agent) return null
  const short = agent.split('/').pop()?.slice(0, 8) ?? agent
  return actor ? `${short} via ${actor}` : short
}

/** The people pand's pose stage found in one image: x, y, score per
 *  keypoint, in image pixels and the model's order. */
export interface Poses {
  id: string
  width: number | null
  height: number | null
  posed: boolean
  model: string | null
  people: { id: string; points: [number, number, number][] }[]
}
export const getPoses = (store: string, id: string) => json<Poses>(`/api/pan/stores/${store}/poses/${id}`)

export const getRegions = (store: string, id: string) => json<Regions>(`/api/pan/stores/${store}/regions/${id}`)

/** Past this many regions the overlay labels only the word in focus. */
export const SEG_BUSY = 40

/** One steady colour per noun, so "leaf" is the same green on every image. */
export function labelHue(label: string): number {
  let h = 0
  for (let i = 0; i < label.length; i++) h = (h * 31 + label.charCodeAt(i)) >>> 0
  return h % 360
}

export const thumbUrl = (id: string, store: string | null = where(id)) => `/api/pan/thumb/${id}${inStore(store)}`
export const mediaUrl = (id: string, store: string | null = where(id)) => `/api/pan/media/${id}${inStore(store)}`

/** One video, as the Pan section lists it. Times are Unix seconds. */
export interface Video {
  id: string
  /** When it was made: the media date if the file carried one, else when Pan's record was made. */
  t: number
  duration: number | null
  width: number | null
  height: number | null
  /** Video sets holding it. */
  sets: string[]
  /** Images it is linked to; for an image-to-video clip, its start still. */
  stills: string[]
  rating: number
  /** 1 picked, 0 none, -1 rejected. */
  flag: number
}

export interface VideoSet {
  id: string
  description: string | null
  count: number
  /** Unix seconds of its oldest and newest clip. */
  first: number
  last: number
}

export interface Videos {
  store: string
  /** Newest first. */
  videos: Video[]
  /** Newest first. */
  sets: VideoSet[]
}

export const getVideos = (store: string) => json<Videos>(`/api/pan/stores/${store}/videos`)
