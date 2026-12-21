// The address bar is shared by every section, so each one owns only what
// follows its own name: #pan/<org>/<store>/set/<id>, #ravel/<org>/<store>/<node>,
// #gitlex/<id>, #horae/<org>/<store>/<item>, #punctum/<org>/<store>/<set>. A section writes its part only while it is the one on
// screen, and the shell remembers each section's last address so switching
// back lands where you left it.

export type SectionId = 'pan' | 'ravel' | 'gitlex' | 'horae' | 'iris' | 'punctum' | 'system'

const last: Partial<Record<SectionId, string>> = {}

/** Which section the address bar names, if any. */
export function hashSection(): SectionId | null {
  const s = location.hash.replace(/^#/, '').split('/')[0]
  return s === 'pan' || s === 'ravel' || s === 'gitlex' || s === 'horae' || s === 'iris' || s === 'punctum' || s === 'system' ? s : null
}

/** This section's part of the address, split on "/", decoded. Empty when
 *  the address names another section. */
export function readHash(section: SectionId): string[] {
  const parts = location.hash.replace(/^#/, '').split('/')
  if (parts[0] !== section) return []
  return parts.slice(1).map((p) => decodeURIComponent(p))
}

/** Write this section's part of the address; ignored unless the section is
 *  the one on screen, so a section loading in the background never moves the
 *  address out from under another. Empty parts at the end are dropped. */
export function writeHash(section: SectionId, parts: (string | null | undefined)[]) {
  if (hashSection() !== section) return
  const p = parts.map((x) => (x ? encodeURIComponent(x) : ''))
  while (p.length && !p[p.length - 1]) p.pop()
  const rest = p.join('/')
  last[section] = rest
  const h = `#${section}${rest ? '/' + rest : ''}`
  if (location.hash !== h) history.replaceState(null, '', `${location.pathname}${location.search}${h}`)
}

/** The shell's move to another section: its last address if that was for
 *  the familiar or store now on screen, otherwise just that familiar's. */
export function showSection(section: SectionId, who: string | null = null) {
  let rest = last[section]
  if (who && section !== 'system' && !(rest === who || rest?.startsWith(who + '/'))) {
    rest = who.split('/').map(encodeURIComponent).join('/')
  }
  const h = `#${section}${rest ? '/' + rest : ''}`
  if (location.hash !== h) history.replaceState(null, '', `${location.pathname}${location.search}${h}`)
}

/** Remember an address the page was opened with, before the section mounts. */
export function rememberHash() {
  const s = hashSection()
  if (s) last[s] = location.hash.replace(/^#/, '').split('/').slice(1).join('/')
}
