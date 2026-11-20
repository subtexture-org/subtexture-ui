// Mirrors the Rust types in src/gitlex/mod.rs.
// Kept as literal unions rather than strings so that a renamed variant on the
// Rust side fails here at build time instead of silently matching nothing in
// a template.

/** How current a soul's graph is, as gitlexd reports it. `current` and
 *  `behind` need the repo's HEAD, which gitlexd does not report yet (asked of
 *  w4r3z 2026-11-06); until then a healthy soul is `synced`, with the commit
 *  it is built to, and nothing claims it is up to date. */
export type GraphFreshness =
  | { state: 'current'; sha: string }
  | { state: 'behind'; sha: string; commits: number | null }
  | { state: 'synced'; sha: string }
  | { state: 'syncing'; sha: string | null }
  | { state: 'error'; message: string }
  | { state: 'empty' }

/** What a sync this section asked gitlexd for is doing, for one soul. */
export type SyncState =
  | { state: 'running'; started_ms: number }
  | { state: 'done'; ms: number; summary: string }
  | { state: 'failed'; ms: number; message: string }

export type RepoFamily =
  | { family: 'soul' }
  | { family: 'kitted'; kit: string }
  | { family: 'plain' }

/** One soul, as /api/gitlex/souls reports it: gitlexd's own row, its
 *  `/info`, and a count over its commits graph. Everything is as of the
 *  commit the store is built to. */
export interface SoulRow {
  /** What the repo is called everywhere here: `{squad}/{username}`, or
   *  `_/{folder name}` for one that has neither yet. */
  id: string
  /** Why gitlexd cannot be asked about this repo, when it cannot. */
  unreachable: string | null
  name: string
  path: string
  kit: string | null
  /** Soul, another kit, or base only. */
  family: RepoFamily
  optional_kits: string[]
  quads: number | null
  graph: GraphFreshness
  synced_to: string | null
  head: string | null
  /** Commits in the store, and the newest one's time. */
  commits: number | null
  last_commit: string | null
  last_sync_ms: number | null
}

export interface SoulsResponse {
  souls: SoulRow[]
}

/** One document's text, or the reason it could not be read.
 *
 *  `error` non-null is not necessarily a fault: a document can be recorded in
 *  the graph and legitimately absent from disk, because the graph records
 *  history and history includes deletions. The panel distinguishes the two. */
export interface FileText {
  path: string
  bytes: number
  text: string | null
  error: string | null
}
