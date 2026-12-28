/** Handle to the mounted viewer, for commands that live outside React. */
import { create } from "zustand"
import { quadOf } from "@/lib/geometry"
import { call } from "@/lib/host"
import { activeTab, get, patchTab, patchView, set, styleFor, useStore, type Tab } from "@/lib/store"
import type { NewAnnot, Quad, Rect } from "@/lib/types"
import { clamp } from "@/lib/utils"
import { addAnnots, attempt } from "@/lib/docs"
import { loadText, rangeRects, ranges } from "./text"
import { rows } from "./layout"

interface ViewerHandle {
  /** Scroll so that `y` (user space) or the page top is at the top of the view. */
  scrollTo(page: number, y?: number | null): void
  /** Bring a rectangle into view without moving when it already is. */
  reveal(page: number, rect: Rect): void
  /** Zoom keeping a client point fixed; the view centre by default. */
  zoomTo(zoom: number, at?: { x: number; y: number }): void
  zoomToRect(page: number, rect: Rect): void
  zoom(): number
  /** The page and user-space point under a client position. */
  locate(x: number, y: number): { page: number; at: [number, number] } | null
  /** The same for the pointer, while it is over the pages. */
  hovered(): { page: number; at: [number, number] } | null
  scrollBy(dx: number, dy: number): void
  /** Nothing more to see in this direction. */
  atEdge(dir: 1 | -1): boolean
  toEnd(): void
  focus(): void
  size(): { width: number; height: number }
}
export type Side = "left" | "right"
const handles = new Map<Side, ViewerHandle>()
export const setViewer = (side: Side, h: ViewerHandle | null) => void (h ? handles.set(side, h) : handles.delete(side))
const inUse = (split: { side: Side } | null): Side => (split?.side === "left" ? "right" : "left")
/** The viewer in use. Asked for each time, because one click can move from one pane to the other. */
export const viewer = () => handles.get(inUse(get().split)) ?? null

/** The zoom each viewer really shows. Viewers report it, so a label can never lag behind the page. */
const useZooms = create<Record<Side, number>>(() => ({ left: 1, right: 1 }))
export const reportZoom = (side: Side, zoom: number) => useZooms.getState()[side] !== zoom && useZooms.setState({ [side]: zoom })
export function useZoom() {
  const side = useStore((s) => inUse(s.split))
  return useZooms((z) => z[side])
}

const ZOOMS = [0.1, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4, 6, 8, 12, 16, 32, 64]
export const zoomTo = (z: number, at?: { x: number; y: number }) => viewer()?.zoomTo(clamp(z, 0.05, 64), at)
export const zoomAfter = (z: number, dir: 1 | -1) => (dir > 0 ? ZOOMS.find((v) => v > z * 1.001) : ZOOMS.findLast((v) => v < z * 0.999))
export function zoomStep(dir: 1 | -1) {
  const next = zoomAfter(viewer()?.zoom() ?? 1, dir)
  if (next) zoomTo(next)
}

export function goTo(page: number, y?: number | null, remember = true) {
  const t = activeTab()
  if (!t) return
  const p = clamp(page, 0, t.doc.page_count - 1)
  // What is typed on a page must be stored before that page leaves the screen.
  if (p !== t.view.page) endEditing()
  if (remember && Math.abs(p - t.view.page) > 0)
    patchTab(t.id, { history: { back: [...t.history.back.slice(-50), t.view.page], forward: [] } })
  patchView({ page: p })
  // After React has laid out a paged view on the new page.
  requestAnimationFrame(() => viewer()?.scrollTo(p, y))
}
export function reveal(page: number, rect: Rect) {
  const t = activeTab()
  if (!t) return
  const far = t.view.page !== page
  if (far) {
    endEditing()
    patchView({ page })
  }
  requestAnimationFrame(() => viewer()?.reveal(page, rect))
}
/** `reading` arrives at the foot of the previous page, where reading backwards goes on. */
export function turnPage(dir: 1 | -1, reading = false) {
  const t = activeTab()
  if (!t) return
  const all = rows(t.view, t.doc.page_count)
  const i = all.findIndex((r) => r.includes(t.view.page))
  const next = all[clamp(i + dir, 0, all.length - 1)]
  if (!next || next === all[i]) return
  goTo(next[0], null, false)
  if (reading && dir < 0) requestAnimationFrame(() => viewer()?.toEnd())
}
export function travel(dir: "back" | "forward") {
  const t = activeTab()
  if (!t) return
  const stack = [...t.history[dir]]
  const to = stack.pop()
  if (to == null) return
  const other = dir === "back" ? "forward" : "back"
  patchTab(t.id, { history: { [dir]: stack, [other]: [...t.history[other], t.view.page] } as Tab["history"] })
  goTo(to, null, false)
}

/** Keeps what is being typed on the page and leaves its editor. */
export function endEditing() {
  const el = document.activeElement
  if (el instanceof HTMLElement && el.matches("input[data-interactive], textarea[data-interactive]")) el.blur()
  if (get().editing) set({ editing: null })
}

/** Selected text as page ranges. */
export async function selectedRanges(t: Tab) {
  if (!t.selection) return []
  const [a, b] = [t.selection.anchor[0], t.selection.focus[0]].sort((x, y) => x - y)
  const lengths = new Map<number, number>()
  for (let p = a; p <= b; p++) lengths.set(p, (await loadText(t.id, t.doc.revision, p)).text.length)
  return ranges(t.selection, (p) => lengths.get(p) ?? 0)
}
export async function copySelection() {
  const t = activeTab()
  if (!t) return
  const r = await selectedRanges(t)
  if (!r.length) return
  await attempt(async () => navigator.clipboard.writeText(await call<string>("text.copy", { doc: t.id, ranges: r })))
}
export async function selectedText() {
  const t = activeTab()
  const r = t ? await selectedRanges(t) : []
  return r.length ? ((await attempt(() => call<string>("text.copy", { doc: t!.id, ranges: r }))) ?? "") : ""
}
export async function selectAll() {
  const t = activeTab()
  if (!t) return
  const last = t.doc.page_count - 1
  const n = (await loadText(t.id, t.doc.revision, last)).text.length
  patchTab(t.id, { selection: { anchor: [0, 0], focus: [last, n] } })
}
/** Turns the text selection into markup annotations, one per page. */
export async function markSelection(kind: NewAnnot["kind"], extra: Partial<NewAnnot> = {}) {
  const t = activeTab()
  if (!t?.selection) return
  const style = styleFor(get().prefs, kind)
  const list: NewAnnot[] = []
  for (const [page, from, to] of await selectedRanges(t)) {
    const text = await loadText(t.id, t.doc.revision, page)
    const quads: Quad[] = rangeRects(text, from, to).map((r) => quadOf(r, t.geometry[page].rotate))
    if (quads.length)
      list.push({ page, kind, quads, color: style.color, opacity: style.opacity, ...(kind === "redact" && { fill: style.fill }), ...extra })
  }
  patchTab(t.id, { selection: null })
  if (list.length) await addAnnots(list, kind === "replace")
}
