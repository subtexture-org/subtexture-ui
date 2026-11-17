// Nouns, verbs and adjectives, found in the page for the text overlay
// (goodlux, 2026-11-17: each kind of word in its own colour, to read a
// long prompt at a glance). The tagger is only fetched the first time the
// overlay asks, so the rest of the page never carries it.
export type Kind = 'n' | 'v' | 'a' | null
export interface Word {
  /** The word with the spaces and marks around it, exactly as written. */
  pre: string
  text: string
  post: string
  kind: Kind
}

type Term = { text: string; pre: string; post: string; tags: string[] }
let lib: Promise<(s: string) => { json(): { terms: Term[] }[] }> | null = null
const done = new Map<string, Word[]>()

// Only words that carry meaning are coloured: "she", "is" and "the" stay
// plain, or the colours would mark every other word and say nothing.
function kindOf(tags: string[]): Kind {
  const has = (t: string) => tags.includes(t)
  if (has('Pronoun') || has('Determiner') || has('Auxiliary') || has('Copula') || has('Modal')) return null
  if (has('Adjective')) return 'a'
  if (has('Verb')) return 'v'
  if (has('Noun')) return 'n'
  return null
}

export function tagged(text: string): Word[] | undefined {
  return done.get(text)
}

export async function tag(text: string): Promise<Word[]> {
  const hit = done.get(text)
  if (hit) return hit
  lib ??= import('compromise/two').then((m) => m.default as never)
  const nlp = await lib
  const words: Word[] = []
  for (const s of nlp(text).json())
    for (const t of s.terms) words.push({ pre: t.pre, text: t.text, post: t.post, kind: kindOf(t.tags) })
  if (done.size > 400) done.clear()
  done.set(text, words)
  return words
}
