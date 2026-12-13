// Everything the horae page asks for, and the shapes it comes back in.

/** One queue item without its payload, as the lists carry it. */
export interface Row {
  id: string
  title: string | null
  process: string
  origin: string | null
  status: string
  step: string | null
  priority: number
  attempts: number
  created: string
  updated: string
  claimed_by: string | null
  last_error: string | null
  prompt: string | null
  set: string | null
  count: number | null
  /** Pan images it delivered, bare ids. */
  images: string[]
}

export interface Queue {
  store: string
  error: string | null
  snapshot: string | null
  counts: { running: number; waiting: number; compose: number; completed: number; failed: number; cancelled: number }
  done: { completed_1h: number; completed_24h: number; failed_24h: number }
  oldest_wait_secs: number | null
  running: Row[]
  /** In the order horaed will take them; the first 200. */
  waiting: Row[]
  compose: Row[]
  /** Newest first; the latest 120. */
  finished: Row[]
}

export interface Health {
  horaed: Record<string, any> | null
  url: string
  error: string | null
}

async function get<T>(path: string): Promise<T> {
  const r = await fetch(`/api/horae${path}`)
  if (!r.ok) {
    let msg = `${r.status}`
    try {
      msg = (await r.json()).error ?? msg
    } catch {}
    throw new Error(msg)
  }
  return r.json()
}

const enc = (store: string) => store.split('/').map(encodeURIComponent).join('/')

export const getHealth = () => get<Health>('/health')
export const getQueue = (store: string) => get<Queue>(`/stores/${enc(store)}/queue`)
export const getItem = (store: string, id: string) => get<Record<string, any>>(`/stores/${enc(store)}/item/${encodeURIComponent(id)}`)
