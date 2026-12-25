// What the punctum section asks for. The screens, axes and choices go
// through /api/punctum to punctumd; the pictures and the list of sets are
// Pan's, by address, as any page could load them.

export type Cand = { imageId: string; mediaId: string; mediaStore?: string | null; slotIndex: number; priorScore: number | null }
export type Slate = {
  samplingStrategy: string | null
  stimulusId: string | null
  candidates: Cand[]
  images?: Promise<HTMLImageElement[]>
}
export type Axis = { id: string; slug: string; title: string; prompt: string; trials: number; scoredImages: number; hasModel: boolean }
export type Health = {
  punctumd: { up: boolean; url: string; version: string | null; error: string | null }
  judge: string | null
  judgeError: string | null
  queue: boolean
  identity: { sending: boolean }
}
export type SetRow = { id: string; count: number; first: number; last: number }
export type PanIndex = { ready: boolean; building: boolean; error: string | null; sets?: SetRow[] }

export async function json<T>(url: string, init?: RequestInit): Promise<T> {
  const r = await fetch(url, init)
  const text = await r.text()
  let body: any = null
  try {
    body = text ? JSON.parse(text) : null
  } catch {
    body = null
  }
  if (!r.ok) throw Object.assign(new Error(body?.error ?? (text || `${r.status}`)), { status: r.status })
  return body as T
}

const part = (store: string) => store.split('/').map(encodeURIComponent).join('/')

export const getHealth = () => json<Health>('/api/punctum/health')
export const getAxes = () => json<{ axes: Axis[] }>('/api/punctum/axes').then((r) => r.axes ?? [])
export const getQueue = (q: URLSearchParams) => json<{ slates: Slate[] }>(`/api/punctum/queue?${q}`)
export const postJob = (kind: 'trial' | 'reject', body: Record<string, unknown>) =>
  json<{ replacementSlate?: Slate | null }>(kind === 'trial' ? '/api/punctum/trials' : '/api/punctum/reject', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  })

/** A store's sets, from Pan's index of it (counts and dates, no members). */
export const getSets = (store: string) => json<PanIndex>(`/api/pan/stores/${part(store)}/index`)

/** The set's full address, as punctumd and Pan name it. */
export const setIri = (store: string, name: string) => `https://subtexture.org/${store}/pan/ImageSet/${name}`

/** A picture by id, naming its Pan store when known: an id can be held by more than one. */
export const media = (id: string, store?: string | null) =>
  `/api/pan/media/${encodeURIComponent(id)}${store ? `?store=${encodeURIComponent(store)}` : ''}`
