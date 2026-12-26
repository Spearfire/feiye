import { CSS_PER_PT, PageTransform } from "@/lib/geometry"
import { snapDown, snapInside } from "@/lib/pixels"
import type { View } from "@/lib/store"
import type { Geometry } from "@/lib/types"

export const GAP = 16

export interface Placed {
  page: number
  x: number
  y: number
  /** Size of the paper: `t`'s, on whole physical pixels. */
  w: number
  h: number
  t: PageTransform
}
export interface Layout {
  pages: Placed[]
  width: number
  height: number
  zoom: number
}

/** Pages shown together on one row. */
export function rows(view: View, count: number): number[][] {
  if (view.mode === "single" || view.mode === "continuous") return Array.from({ length: count }, (_, i) => [i])
  const out: number[][] = []
  let i = 0
  if (view.cover && count) out.push([i++])
  for (; i < count; i += 2) out.push(i + 1 < count ? [i, i + 1] : [i])
  return out
}

function size(g: Geometry, turns: number) {
  return turns % 2 ? { w: g.height, h: g.width } : { w: g.width, h: g.height }
}

export function computeLayout(geo: Geometry[], view: View, vw: number, vh: number): Layout {
  const all = rows(view, geo.length)
  const paged = view.mode === "single" || view.mode === "double"
  const current = Math.max(0, all.findIndex((r) => r.includes(view.page)))
  const shown = paged ? all.slice(current, current + 1) : all
  const double = view.mode === "double" || view.mode === "double-continuous"

  // One page at a time is fitted by itself. While scrolling, the largest page decides for all,
  // because a zoom that changed under the reader's eyes would be worse than a margin.
  let zoom = view.zoom
  if (view.fit !== "none") {
    let [w, h] = [1, 1]
    for (const p of paged ? (all[current] ?? []) : geo.keys()) {
      const s = size(geo[p], view.turns)
      w = Math.max(w, s.w)
      h = Math.max(h, s.h)
    }
    const cols = double ? 2 : 1
    const zw = (vw - GAP * (cols + 1)) / (w * cols * CSS_PER_PT)
    const zh = (vh - GAP * 2) / (h * CSS_PER_PT)
    zoom = Math.max(0.05, view.fit === "width" ? zw : Math.min(zw, zh))
  }
  const scale = zoom * CSS_PER_PT
  const placedRows = shown.map((r) => r.map((page) => ({ page, t: new PageTransform(geo[page], scale, view.turns) })))
  const rowWidth = (r: { t: PageTransform }[]) =>
    double ? Math.max(...r.map((p) => p.t.width)) * 2 + GAP : (r[0]?.t.width ?? 0)
  const widest = placedRows.reduce((m, r) => Math.max(m, rowWidth(r)), 0) + GAP * 2
  // Room beside the pages is the window's own, or grows by the same whole pixels on both sides.
  const width = widest > vw + 0.5 ? vw + 2 * snapDown((widest - vw) / 2 + 1) : vw
  const pages: Placed[] = []
  let y = GAP
  for (const r of placedRows) {
    const facing = double && (r.length === 2 || !view.cover || r[0].page !== 0)
    const sizes = r.map(({ t }) => ({
      w: facing ? snapDown(t.width + 0.5 / (devicePixelRatio || 1)) : snapInside(t.width, width),
      h: snapDown(t.height + 0.5 / (devicePixelRatio || 1)),
    }))
    const h = Math.max(...sizes.map((s) => s.h))
    // Facing pages meet at the centre line.
    const left = snapDown((width - GAP) / 2)
    r.forEach(({ page, t }, i) => {
      const s = sizes[i]
      const x = !facing ? (width - s.w) / 2 : i ? width - left : left - s.w
      pages.push({ page, x, y: y + snapDown((h - s.h) / 2), ...s, t })
    })
    y += h + GAP
  }
  const total = y
  if (paged && total < vh) for (const p of pages) p.y += snapDown((vh - total) / 2)
  return { pages, width, height: Math.max(total, paged ? vh : 0), zoom }
}

/** Index of the first page whose bottom edge is below `y` (pages are sorted by y). */
export function firstVisible(l: Layout, y: number) {
  let lo = 0
  let hi = l.pages.length - 1
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    const p = l.pages[mid]
    if (p.y + p.h < y) lo = mid + 1
    else hi = mid
  }
  return Math.max(0, lo - 1)
}
