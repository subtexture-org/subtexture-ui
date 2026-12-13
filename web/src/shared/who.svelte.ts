// Who is on screen: one familiar or store, chosen in the shell's sidebar and
// followed by every app, so going from Pan to ravel keeps the same soul.
// Its id is `org/store`, the key every daemon uses for the same store.

export interface WhoEntry {
  id: string
  org: string
  store: string
  /** `familiar` for a repo on the soul kit, `store` for anything else. */
  kind: 'familiar' | 'store'
  /** The apps that hold this store: git-lex, pan, ravel, horae, punctum. */
  apps: string[]
  kit: string | null
}

export const who = $state<{ id: string | null; entries: WhoEntry[]; error: string | null }>({
  id: null,
  entries: [],
  error: null,
})

/** The address bar's `org/store`, when it names one: every app's address
 *  starts with it (#pan/<org>/<store>/…). */
export function whoFromHash(): string | null {
  const [, o, s] = location.hash.replace(/^#/, '').split('/')
  return o && s ? `${decodeURIComponent(o)}/${decodeURIComponent(s)}` : null
}

export async function loadWho() {
  try {
    const r = await fetch('/api/who')
    if (!r.ok) throw new Error((await r.text()) || `${r.status}`)
    const d = (await r.json()) as { entries: WhoEntry[]; error: string | null }
    who.entries = d.entries
    who.error = d.error
  } catch (e) {
    who.error = (e as Error).message
  }
}
