import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { boundsOf } from "@/lib/geometry"
import { activeTab, get, patchTab, patchView, useStore, useTab, type Tab, type Tool } from "@/lib/store"
import type { Rect } from "@/lib/types"
import { clamp, cn } from "@/lib/utils"
import { endEditing, setViewer, turnPage, zoomTo } from "./api"
import { computeLayout, firstVisible, GAP } from "./layout"
import { PageMenu } from "./page-menu"
import { PageView } from "./page-view"

const CROSS: Tool[] = ["hand", "select", "edit-content", "eraser"]
const cursorFor = (tool: Tool) =>
  tool === "hand" ? "cursor-grab active:cursor-grabbing" : tool === "zoom" ? "cursor-zoom-in" : CROSS.includes(tool) ? "" : "cursor-crosshair"

/** A point on a page that should stay put when the layout changes. */
interface Anchor {
  page: number
  /** Fractions of the page box. */
  fx: number
  fy: number
  /** Offset inside the viewport. */
  sx: number
  sy: number
}

/** Where each open document was left, to the point rather than the page. */
const places = new Map<number, Anchor>()

export function Viewer() {
  const tab = useTab()
  return tab ? <ViewerFor key={tab.id} tab={tab} /> : null
}

function ViewerFor({ tab }: { tab: Tab }) {
  const box = useRef<HTMLDivElement>(null)
  const anchor = useRef<Anchor | null>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [scroll, setScroll] = useState({ left: 0, top: 0 })
  const tool = useStore((s) => s.tool)
  const paper = useStore((s) => s.prefs.paper)
  const smooth = useStore((s) => s.prefs.smooth)
  const { view, geometry } = tab
  const paged = view.mode === "single" || view.mode === "double"

  useLayoutEffect(() => {
    const el = box.current!
    const measure = () => setSize({ width: el.clientWidth, height: el.clientHeight })
    measure()
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  // In scrolling modes the current page only matters for fit zoom, which follows its size.
  const fitPage = view.fit === "none" && !paged ? 0 : view.page
  const fitKey = paged ? fitPage : `${geometry[fitPage]?.width}x${geometry[fitPage]?.height}`
  const layout = useMemo(
    () => computeLayout(geometry, view, size.width, size.height),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [geometry, view.mode, view.cover, view.zoom, view.fit, view.turns, fitKey, size],
  )
  const live = useRef({ layout, view, paged })
  live.current = { layout, view, paged }

  const capture = useCallback((sx?: number, sy?: number) => {
    const el = box.current
    const { layout, view } = live.current
    if (!el || !layout.pages.length) return
    const px = sx ?? el.clientWidth / 2
    const py = sy ?? Math.min(80, el.clientHeight / 3)
    const x = el.scrollLeft + px
    const y = el.scrollTop + py
    let p = layout.pages[firstVisible(layout, y)]
    for (const q of layout.pages.slice(Math.max(0, layout.pages.indexOf(p)), layout.pages.indexOf(p) + 4))
      if (y >= q.y - GAP && x >= q.x - GAP) p = q
    if (sx == null && (view.mode === "single" || view.mode === "double")) p = layout.pages[0]
    anchor.current = { page: p.page, fx: (x - p.x) / p.t.width, fy: (y - p.y) / p.t.height, sx: px, sy: py }
    places.set(tab.id, anchor.current)
  }, [tab.id])

  const scrollTo = useCallback(
    (page: number, y?: number | null) => {
      const el = box.current
      const p = live.current.layout.pages.find((p) => p.page === page)
      if (!el || !p) return
      const [cx0, , cx1, cy1] = p.t.geo.crop
      const b = y == null ? null : p.t.box([cx0, Math.min(y, cy1), cx1, Math.min(y, cy1)])
      const vertical = p.t.rot % 180 === 0
      const top = p.y - GAP + (b && vertical ? Math.max(0, b.top) : 0)
      const wide = live.current.layout.width > el.clientWidth
      el.scrollTo({ top, ...(wide && { left: (live.current.layout.width - el.clientWidth) / 2 }) })
      capture()
    },
    [capture],
  )

  // First display: go to the remembered page once sizes are known.
  const placed = useRef(false)
  useLayoutEffect(() => {
    const el = box.current!
    if (!size.width) return
    if (!placed.current) {
      placed.current = true
      const known = places.get(tab.id)
      // A page chosen while another document was in front wins over the old place.
      if (known?.page !== view.page && !(known && Math.abs(known.page - view.page) < 2 && !paged)) return scrollTo(view.page)
      anchor.current = known
    }
    const a = anchor.current
    const p = a && layout.pages.find((p) => p.page === a.page)
    if (!a || !p) return
    el.scrollLeft = p.x + a.fx * p.t.width - a.sx
    el.scrollTop = p.y + a.fy * p.t.height - a.sy
    setScroll({ left: el.scrollLeft, top: el.scrollTop })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [layout])

  useEffect(() => {
    setViewer({
      scrollTo,
      reveal(page: number, rect: Rect) {
        const el = box.current
        const p = live.current.layout.pages.find((p) => p.page === page)
        if (!el || !p) return
        const b = p.t.box(rect)
        const [l, t] = [p.x + b.left, p.y + b.top]
        const inside =
          t >= el.scrollTop + 24 && t + b.height <= el.scrollTop + el.clientHeight - 24 && l >= el.scrollLeft && l + b.width <= el.scrollLeft + el.clientWidth
        if (inside) return
        el.scrollTo({ top: t - el.clientHeight / 3, left: l - el.clientWidth / 2 + b.width / 2 })
      },
      zoomTo(zoom, at) {
        const el = box.current!
        const r = el.getBoundingClientRect()
        capture(at ? at.x - r.left : r.width / 2, at ? at.y - r.top : r.height / 2)
        patchView({ zoom, fit: "none" })
      },
      zoomToRect(page, rect) {
        const el = box.current!
        const p = live.current.layout.pages.find((p) => p.page === page)
        if (!p) return
        const b = p.t.box(rect)
        const k = Math.min(el.clientWidth / b.width, el.clientHeight / b.height) * 0.94
        anchor.current = {
          page, fx: (b.left + b.width / 2) / p.t.width, fy: (b.top + b.height / 2) / p.t.height, sx: el.clientWidth / 2, sy: el.clientHeight / 2,
        }
        patchView({ zoom: clamp(live.current.layout.zoom * k, 0.05, 64), fit: "none" })
      },
      zoom: () => live.current.layout.zoom,
      locate(x, y) {
        const r = box.current?.getBoundingClientRect()
        if (!r) return null
        const [px, py] = [x - r.left + box.current!.scrollLeft, y - r.top + box.current!.scrollTop]
        const p = live.current.layout.pages.find((p) => px >= p.x && px <= p.x + p.t.width && py >= p.y && py <= p.y + p.t.height)
        return p ? { page: p.page, at: p.t.toUser([px - p.x, py - p.y]) } : null
      },
      atEdge(dir) {
        const el = box.current
        return !el || (dir > 0 ? el.scrollTop + el.clientHeight >= el.scrollHeight - 2 : el.scrollTop <= 1)
      },
      toEnd: () => box.current?.scrollTo({ top: box.current.scrollHeight }),
      scrollBy: (dx, dy) => box.current?.scrollBy({ left: dx, top: dy }),
      focus: () => box.current?.focus({ preventScroll: true }),
      size: () => ({ width: box.current?.clientWidth ?? 0, height: box.current?.clientHeight ?? 0 }),
    })
    return () => setViewer(null)
  }, [scrollTo, capture])

  const frame = useRef(0)
  const onScroll = () => {
    cancelAnimationFrame(frame.current)
    frame.current = requestAnimationFrame(() => {
      const el = box.current
      if (!el) return
      setScroll({ left: el.scrollLeft, top: el.scrollTop })
      capture()
      const { layout, view, paged } = live.current
      if (paged || !layout.pages.length) return
      const atEnd = el.scrollTop + el.clientHeight >= el.scrollHeight - 2 && el.scrollTop > 0
      const mid = el.scrollTop + el.clientHeight / 2
      let current = atEnd ? layout.pages[layout.pages.length - 1] : layout.pages[firstVisible(layout, mid)]
      if (!atEnd)
        for (const p of layout.pages.slice(layout.pages.indexOf(current), layout.pages.indexOf(current) + 4)) if (p.y <= mid && p.y > current.y) current = p
      // Both pages of a spread are "current": keep whichever is set.
      const sameRow = layout.pages.find((p) => p.page === view.page)?.y === current.y
      if (current.page !== view.page && !sameRow) patchView({ page: current.page }, tab.id)
    })
  }

  // Ctrl+wheel and touchpad pinch zoom around the pointer.
  useEffect(() => {
    const el = box.current!
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault()
        zoomTo(live.current.layout.zoom * Math.exp(-clamp(e.deltaY, -120, 120) / (Math.abs(e.deltaY) < 40 ? 100 : 500)), { x: e.clientX, y: e.clientY })
        return
      }
      if (!live.current.paged || e.shiftKey) return
      const atTop = el.scrollTop <= 0
      const atEnd = el.scrollTop + el.clientHeight >= el.scrollHeight - 1
      if ((e.deltaY > 0 && atEnd) || (e.deltaY < 0 && atTop)) {
        e.preventDefault()
        const now = performance.now()
        if (now - lastTurn.current < 180) return
        lastTurn.current = now
        turnPage(e.deltaY > 0 ? 1 : -1, true)
      }
    }
    el.addEventListener("wheel", wheel, { passive: false })
    return () => el.removeEventListener("wheel", wheel)
  }, [])
  const lastTurn = useRef(0)

  // Hand tool, middle button and space-drag all pan.
  const pan = useRef<{ x: number; y: number; left: number; top: number } | null>(null)
  const onPointerDown = (e: React.PointerEvent) => {
    const el = box.current!
    if (e.button === 1 || (e.button === 0 && get().tool === "hand" && !(e.target as Element).closest("[data-interactive]"))) {
      e.preventDefault()
      pan.current = { x: e.clientX, y: e.clientY, left: el.scrollLeft, top: el.scrollTop }
      el.setPointerCapture(e.pointerId)
    } else if (e.button === 0 && !(e.target as Element).closest("[data-page]")) {
      const t = activeTab()
      if (t && (t.selection || t.selected.length)) patchTab(t.id, { selection: null, selected: [] })
      endEditing()
    }
  }
  const onPointerMove = (e: React.PointerEvent) => {
    const p = pan.current
    if (p) box.current!.scrollTo({ left: p.left - (e.clientX - p.x), top: p.top - (e.clientY - p.y) })
  }

  const overscan = Math.max(400, size.height * 0.75)
  const shown = []
  if (size.width) {
    for (let i = firstVisible(layout, scroll.top - overscan); i < layout.pages.length; i++) {
      const p = layout.pages[i]
      if (p.y > scroll.top + size.height + overscan) break
      shown.push(p)
    }
  }
  // The page a selection started on receives the pointer until the drag ends.
  const start = tab.selection && layout.pages.find((p) => p.page === tab.selection!.anchor[0])
  if (start && size.width && !shown.includes(start)) shown.push(start)
  const mid = scroll.top + size.height / 2
  const selectedAnnots = tab.annots?.filter((a) => tab.selected.includes(a.id)) ?? []
  const selectionBounds = selectedAnnots.length ? boundsOf(selectedAnnots.flatMap((a) => [[a.rect[0], a.rect[1]], [a.rect[2], a.rect[3]]])) : null

  return (
    <PageMenu tab={tab}>
    <div
      ref={box}
      tabIndex={0}
      role="document"
      aria-label={tab.doc.name}
      data-testid="viewer"
      className={cn("bg-desk relative size-full overflow-auto outline-none", cursorFor(tool), paper !== "normal" && `paper-${paper}`)}
      style={{ scrollBehavior: "auto", overflowAnchor: "none", scrollbarGutter: "stable both-edges" }}
      onScroll={onScroll}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={() => (pan.current = null)}
      onPointerCancel={() => (pan.current = null)}
    >
      <div className="relative" style={{ width: layout.width, height: layout.height }}>
        {shown.map((p) => {
          const v = {
            left: Math.max(0, scroll.left - p.x),
            top: Math.max(0, scroll.top - p.y),
            right: Math.min(p.t.width, scroll.left + size.width - p.x),
            bottom: Math.min(p.t.height, scroll.top + size.height - p.y),
          }
          const on = v.right > v.left && v.bottom > v.top
          return (
            <PageView
              key={p.page}
              tab={tab}
              page={p.page}
              t={p.t}
              x={p.x}
              y={p.y}
              visible={on ? v : null}
              priority={on ? 0 : Math.abs(p.y + p.t.height / 2 - mid) / size.height}
              selectionBounds={selectedAnnots.some((a) => a.page === p.page) ? selectionBounds : null}
              smooth={smooth}
            />
          )
        })}
      </div>
    </div>
    </PageMenu>
  )
}
