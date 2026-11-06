import type { SoulsResponse, FileText, SyncState } from './types'

async function json<T>(r: Response): Promise<T> {
  if (!r.ok) throw new Error((await r.text()) || `${r.status} ${r.statusText}`)
  return r.json() as Promise<T>
}

export const api = {
  souls: () => fetch('/api/gitlex/souls').then(json<SoulsResponse>),

  /** What every sync this section asked for is doing, keyed by genesis sha. */
  syncs: () => fetch('/api/gitlex/sync').then(json<Record<string, SyncState>>),

  /** Ask gitlexd to sync one soul. Returns as soon as it has started — lUX
   *  takes minutes — so the caller polls `syncs()`. */
  sync: (genesis: string) => fetch(`/api/gitlex/sync/${genesis}`, { method: 'POST' }).then(json<{ ok: boolean }>),

  /** The text of one document, from gitlexd once it serves it (asked
   *  2026-11-06); until then the reply says so and the panel shows that.
   *
   *  Deliberately NOT a SPARQL query. The store holds a document's facts, not
   *  its prose — no query returns the words. Failure is returned rather than
   *  thrown, because "recorded in the graph but no longer on disk" is a true
   *  fact about history, not a bug, and the panel should say so rather than
   *  showing an error box. */
  file: async (genesis: string, path: string): Promise<FileText> => {
    const r = await fetch(`/api/gitlex/file/${genesis}?path=${encodeURIComponent(path)}`)
    if (!r.ok) return { path, error: (await r.text()) || `${r.status}`, text: null, bytes: 0 }
    const d = (await r.json()) as { path: string; bytes: number; text: string }
    return { ...d, error: null }
  },

}

/** Run a SPARQL query against one soul, addressed by the repo's permanent
 *  identity rather than by a port. If the daemon is down, or does not hold
 *  that soul, this fails loudly and says which — it never falls through to
 *  whatever else happens to be listening.
 *
 *  The endpoint speaks the W3C SPARQL protocol, so results arrive as a term
 *  object per binding: `{"n":{"type":"literal","value":"W3BL0RD"}}`. Flattened
 *  here to plain strings, since every caller wants the value. An unbound
 *  variable is ABSENT from its binding rather than null, which is why callers
 *  must treat optional columns as possibly-undefined. */
export async function sparql<T = Record<string, string>>(
  genesis: string,
  query: string,
): Promise<T[]> {
  const r = await fetch(`/api/gitlex/souls/${genesis}/sparql`, {
    method: 'POST',
    headers: {
      'content-type': 'application/sparql-query',
      accept: 'application/sparql-results+json',
    },
    body: query,
  })
  if (!r.ok) throw new Error((await r.text()) || `query failed: ${r.status}`)
  const body = await r.json()
  const bindings: Record<string, { value: string }>[] = body?.results?.bindings ?? []
  return bindings.map((b) => {
    const row: Record<string, string> = {}
    for (const [k, term] of Object.entries(b)) {
      if (term && typeof term.value === 'string') row[k] = term.value
    }
    return row as T
  })
}
