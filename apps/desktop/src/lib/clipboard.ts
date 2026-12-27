/** Copying, pasting and nudging comments and page items inside a document. */
import { beforeSettling, change } from "./docs"
import { activeTab, get, patchTab, set, tabById, type Tab } from "./store"
import type { Annot, Point } from "./types"

const annotIds = (t: Tab) => t.selected.filter((s) => !/^(field|content):/.test(s))
export const canCopyItems = () => !!activeTab() && annotIds(activeTab()!).length > 0
export const canPasteItems = () => get().clip?.doc === get().active

export function copyItems() {
  const t = activeTab()
  if (t) set({ clip: { doc: t.id, ids: annotIds(t), times: 0 } })
}
export async function duplicateItems() {
  copyItems()
  await pasteItems()
}
/** Pastes at a point, in the same place on another page, or a little off the original. */
export async function pasteItems(page?: number, at?: Point) {
  const { clip } = get()
  const t = activeTab()
  if (!t || clip?.doc !== t.id) return
  const originals = t.annots?.filter((a) => clip.ids.includes(a.id)) ?? []
  if (!originals.length) return set({ clip: null })
  const to = page ?? t.view.page
  const times = originals[0].page === to ? clip.times + 1 : clip.times
  let [dx, dy] = originals[0].page === to ? [12 * times, -12 * times] : [0, 0]
  if (at) [dx, dy] = [at[0] - (originals[0].rect[0] + originals[0].rect[2]) / 2, at[1] - (originals[0].rect[1] + originals[0].rect[3]) / 2]
  const made = await change<Annot[]>("annot.duplicate", { ids: clip.ids, page: to, dx, dy })
  if (!made) return
  set({ clip: { ...clip, times } })
  patchTab(t.id, { selected: made.map((a) => a.id) })
}

let nudge: { doc: number; dx: number; dy: number; timer: number } | null = null
/** Moves the selection by screen steps. Quick presses become one undoable move. */
export function nudgeItems(x: number, y: number): boolean {
  const t = activeTab()
  if (!t?.selected.length || t.selected.some((s) => s.startsWith("content:"))) return false
  const page = t.annots?.find((a) => t.selected.includes(a.id))?.page ?? t.view.page
  const turns = ((((t.geometry[page]?.rotate ?? 0) / 90 + t.view.turns) % 4) + 4) % 4
  // Screen directions, in the page's own turned coordinates.
  const [dx, dy] = [[x, -y], [y, x], [-x, y], [-y, -x]][turns]
  if (nudge) clearTimeout(nudge.timer)
  const now = nudge?.doc === t.id ? nudge : { doc: t.id, dx: 0, dy: 0 }
  nudge = { doc: t.id, dx: now.dx + dx, dy: now.dy + dy, timer: window.setTimeout(() => void flush(), 160) }
  return true
}
async function flush() {
  const n = nudge
  nudge = null
  if (n) clearTimeout(n.timer)
  const t = n && tabById(n.doc)
  if (!n || !t || get().active !== n.doc) return
  const ids = annotIds(t).filter((id) => t.annots?.some((a) => a.id === id && !a.locked && a.editable && !a.quads))
  if (ids.length) await change("annot.move", { ids, dx: n.dx, dy: n.dy })
  for (const s of t.selected.filter((s) => s.startsWith("field:"))) {
    const f = t.fields?.find((f) => `field:${f.id}` === s)
    if (f) await change("form.update", { id: f.id, patch: { rect: [f.rect[0] + n.dx, f.rect[1] + n.dy, f.rect[2] + n.dx, f.rect[3] + n.dy] } })
  }
}
beforeSettling(flush)
