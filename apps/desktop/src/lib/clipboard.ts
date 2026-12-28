/** Copying, pasting and nudging comments and page items inside a document. */
import { beforeSettling, change } from "./docs"
import { activeTab, get, patchTab, set, tabById, type Tab } from "./store"
import type { Annot, Point, Rect } from "./types"
import { clamp } from "./utils"
import { viewer } from "@/viewer/api"

const annotIds = (t: Tab) => t.selected.filter((s) => !/^(field|content):/.test(s))
export const canCopyItems = () => !!activeTab() && annotIds(activeTab()!).length > 0
export const canPasteItems = () => get().clip?.doc === get().active

export function copyItems() {
  const t = activeTab()
  if (t) set({ clip: { doc: t.id, ids: annotIds(t), at: "", times: 0 } })
}
/** The copies lie next to the originals. */
export async function duplicateItems() {
  copyItems()
  await put()
}
/** Pastes where the pointer is. Stamps keep their place on that page, unless the settings say otherwise. */
export async function pasteItems(spot = viewer()?.hovered() ?? undefined) {
  const items = copied()
  const stamps = items.length > 0 && items.every((a) => a.kind === "stamp" && a.subject !== "Signature")
  await put(spot?.page ?? activeTab()?.view.page, stamps && !get().prefs.stamps_at_cursor ? undefined : spot?.at)
}
const copied = () => activeTab()?.annots?.filter((a) => get().clip?.ids.includes(a.id)) ?? []
/** Copies everything to a page, around a point there or in the same place. */
async function put(page?: number, at?: Point) {
  const { clip } = get()
  const t = activeTab()
  if (!t || clip?.doc !== t.id) return
  const originals = copied()
  if (!originals.length) return set({ clip: null })
  const to = page ?? originals[0].page
  // Pasting once more in the same place must not hide one copy under the other.
  const place = `${to} ${at ?? ""}`
  const times = clip.at === place ? clip.times + 1 : !at && to === originals[0].page ? 1 : 0
  let [dx, dy] = [12 * times, -12 * times]
  if (at) {
    const all = originals.map((a) => a.rect).reduce<Rect>((r, b) => [Math.min(r[0], b[0]), Math.min(r[1], b[1]), Math.max(r[2], b[2]), Math.max(r[3], b[3])], originals[0].rect)
    const [x0, y0, x1, y1] = t.geometry[to].crop
    // All of it stays on the page, even when pointing at its edge.
    dx = clamp(dx + at[0] - (all[0] + all[2]) / 2, x0 - all[0], Math.max(x0 - all[0], x1 - all[2]))
    dy = clamp(dy + at[1] - (all[1] + all[3]) / 2, y0 - all[1], Math.max(y0 - all[1], y1 - all[3]))
  }
  const made = await change<Annot[]>("annot.duplicate", { ids: clip.ids, page: to, dx, dy })
  if (!made) return
  set({ clip: { ...clip, at: place, times } })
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
