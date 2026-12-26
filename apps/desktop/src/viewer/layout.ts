import { CSS_PER_PT, PageTransform } from "@/lib/geometry"
import type { View } from "@/lib/store"
import type { Geometry } from "@/lib/types"

export const GAP = 16

export interface Placed {
  page: number
  x: number
  y: number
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

  // Fit modes follow the row being read, so mixed page sizes behave.
  let zoom = view.zoom
  if (view.fit !== "none") {
    const row = (all[current] ?? []).map((p) => size(geo[p], view.turns))
    const cols = double ? 2 : 1
    const w = Math.max(...row.map((r) => r.w), 1) * cols
    const h = Math.max(...row.map((r) => r.h), 1)
    const zw = (vw - GAP * (cols + 1)) / (w * CSS_PER_PT)
    const zh = (vh - GAP * 2) / (h * CSS_PER_PT)
    zoom = Math.max(0.05, view.fit === "width" ? zw : Math.min(zw, zh))
  }
  const scale = zoom * CSS_PER_PT
  const placedRows = shown.map((r) => r.map((page) => ({ page, t: new PageTransform(geo[page], scale, view.turns) })))
  const rowWidth = (r: { t: PageTransform }[]) =>
    double ? Math.max(...r.map((p) => p.t.width)) * 2 + GAP : (r[0]?.t.width ?? 0)
  const width = Math.max(vw, ...placedRows.map((r) => rowWidth(r) + GAP * 2))
  const pages: Placed[] = []
  let y = GAP
  for (const r of placedRows) {
    const h = Math.max(...r.map((p) => p.t.height))
    r.forEach(({ page, t }, i) => {
      let x = (width - t.width) / 2
      // Facing pages meet at the centre line.
      if (double && (r.length === 2 || !view.cover || page !== 0)) x = i ? (width + GAP) / 2 : (width - GAP) / 2 - t.width
      pages.push({ page, x: Math.round(x), y: Math.round(y + (h - t.height) / 2), t })
    })
    y += h + GAP
  }
  const total = y
  if (paged && total < vh) for (const p of pages) p.y += Math.round((vh - total) / 2)
  return { pages, width, height: Math.max(total, paged ? vh : 0), zoom }
}

/** Index of the first page whose bottom edge is below `y` (pages are sorted by y). */
export function firstVisible(l: Layout, y: number) {
  let lo = 0
  let hi = l.pages.length - 1
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    const p = l.pages[mid]
    if (p.y + p.t.height < y) lo = mid + 1
    else hi = mid
  }
  return Math.max(0, lo - 1)
}
