// Everything the iris page asks for, and the shapes it comes back in.

/** iris's own /iris/health answer, passed through. Fields iris may leave
 *  out are optional, so an older or newer iris still draws. */
export interface IrisHealth {
  ok?: boolean
  version?: string
  startedAt?: string
  authMode?: string
  config_source?: string
  configuredCapabilities?: string[]
  ready?: Record<string, boolean>
  local_models_load_at_boot?: boolean
  sidecars?: Record<string, Sidecar>
  upstreamLastAnswer?: Record<string, { ok?: boolean; status?: string; detail?: string | null; at?: string }>
  percept?: {
    enabled?: boolean
    nodes?: Record<string, { url?: string; online?: boolean; ready?: boolean; error?: string | null }>
    age_s?: number
  }
  last2h?: Activity & { byKind?: Record<string, Activity>; p95Ms?: number; maxMs?: number }
  [k: string]: unknown
}

export interface Sidecar {
  enabled?: boolean
  url?: string
  up?: boolean
  status?: number
  ms?: number
  age_s?: number
  tier?: string
  models?: Record<string, string>
  /** The model a helper names, and where and how it runs, when it says. */
  model?: string
  provider?: string
  backend?: string
  ready?: Record<string, boolean>
  local_models_load_at_boot?: boolean
}

export interface Activity {
  processed?: number
  failed?: number
  meanMs?: number
  /** Calls that worked and calls that failed, one count per bucket of
   *  bucketSeconds, oldest first, starting at bucketStartEpoch. */
  processedBuckets?: number[]
  failedBuckets?: number[]
  bucketSeconds?: number
  bucketStartEpoch?: number
}

export interface Health {
  iris: IrisHealth | null
  url: string
  error: string | null
}

/** One entry of the stack's controls contract. */
export interface Control {
  id: string
  label?: string
  kind?: string
  value?: unknown
  target?: unknown
  options?: { value: unknown; label?: string; disabled?: boolean; reason?: string }[]
  state?: string
  detail?: string
  help?: string
  capability?: string
  costs?: { amount?: number; currency?: string; per?: string } | null
  needsRestart?: boolean
  source?: string
  group?: string
  /** Whether this caller may change it, and if not, why. */
  canChange?: boolean
  cannotChangeReason?: string
  /** How soon to read it again while changing; null when it waits for a
   *  person (a restart), not a timer. */
  retryAfterMs?: number | null
  confirm?: string
  actionLabel?: string
}

export interface Controls {
  /** False while iris does not serve a controls list at all. */
  offered: boolean
  controls: Control[]
  error: string | null
}

async function get<T>(path: string): Promise<T> {
  const r = await fetch(`/api/iris${path}`)
  if (!r.ok) {
    let msg = `${r.status}`
    try {
      msg = (await r.json()).error ?? msg
    } catch {}
    throw new Error(msg)
  }
  return r.json()
}

export const getHealth = () => get<Health>('/health')
export const getControls = () => get<Controls>('/controls')
