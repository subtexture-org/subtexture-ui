// What the shell hands every section, and what the shell knows about each
// daemon. Look and plumbing only: nothing here knows what a store, a soul or
// a memory is.

export interface SectionProps {
  /** True while this section is the one on screen. Keys and the address bar
   *  are the section's only while it is. */
  active: boolean
}

export interface DaemonHealth {
  up: boolean
  url: string
  version: string | null
  error: string | null
}

export type Sections = Record<'pan' | 'ravel' | 'gitlex' | 'horae' | 'iris' | 'punctum', DaemonHealth>
