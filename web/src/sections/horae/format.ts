/** How long ago, short: 40s, 12m, 3h, 2d. */
export function ago(t: string | null | undefined, now = Date.now()): string {
  if (!t) return ''
  const s = Math.max(0, Math.round((now - Date.parse(t)) / 1000))
  return span(s)
}

/** A number of seconds, short. */
export function span(s: number): string {
  if (s < 90) return `${s}s`
  if (s < 90 * 60) return `${Math.round(s / 60)}m`
  if (s < 36 * 3600) return `${Math.round(s / 3600)}h`
  return `${Math.round(s / 86400)}d`
}

/** A local date and time, to the minute. */
export function when(t: string | null | undefined): string {
  if (!t) return ''
  const d = new Date(t)
  return isNaN(+d) ? t : d.toLocaleString(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
}

export const n = (x: number) => x.toLocaleString()
