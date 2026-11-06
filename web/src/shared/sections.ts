// What the shell hands every section, and what the shell knows about each
// daemon. Look and plumbing only: nothing here knows what a store, a soul or
// a memory is.
import type { Snippet } from 'svelte'

export interface SectionProps {
  /** True while this section is the one on screen. Keys and the address bar
   *  are the section's only while it is. */
  active: boolean
  /** The section switcher; each section draws it at the right of its top bar. */
  nav: Snippet
}

export interface DaemonHealth {
  up: boolean
  url: string
  version: string | null
  error: string | null
}

export type Sections = Record<'pan' | 'ravel' | 'gitlex', DaemonHealth>
