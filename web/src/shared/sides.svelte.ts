// Whether the left and right panels are out, shared by every section, so
// switching apps never moves the stage (per goodlux). Remembered across
// reloads.

export interface Sides {
  left: boolean
  right: boolean
}

const KEY = 'subtexture.sides'

function read(): Sides {
  try {
    const saved = localStorage.getItem(KEY)
    // Pan kept these alongside its filmstrips before they were shared.
    const old = saved ?? localStorage.getItem('pan.panels') ?? '{}'
    const v = JSON.parse(old)
    return { left: v.left !== false, right: v.right !== false }
  } catch {
    return { left: true, right: true }
  }
}

export const sides = $state<Sides>(read())

export function setSides(p: Partial<Sides>) {
  Object.assign(sides, p)
  try {
    localStorage.setItem(KEY, JSON.stringify({ left: sides.left, right: sides.right }))
  } catch {}
}

/** Both sides away, or both back: what Tab does in every section. */
export function toggleSides() {
  const open = !(sides.left || sides.right)
  setSides({ left: open, right: open })
}
