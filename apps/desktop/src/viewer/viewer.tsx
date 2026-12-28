import { FileText, X } from "lucide-react"
import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { Choice, IconButton } from "@/components/parts"
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable"
import { activeTab, get, patchTab, patchView, set, swapPanes, useStore, useTab, type Tab, type View } from "@/lib/store"
import { useRatio, useSnapped, watchSize } from "@/lib/pixels"
import type { Rect } from "@/lib/types"
import { clamp, cn } from "@/lib/utils"
import { endEditing, reportZoom, setViewer, turnPage, zoomAfter, type Side } from "./api"
import { computeLayout, firstVisible, GAP, type Placed } from "./layout"
import { PageMenu } from "./page-menu"
import { PageView } from "./page-view"
import { lookOf } from "./picture"
import { LATER, requestRender, type Ticket } from "./render-queue"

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
const places = new Map<string, Anchor>()

export function Viewer() {
  const tab = useTab()
  const split = useStore((s) => s.split)
  const beside = useStore((s) => s.tabs.find((t) => t.id === s.split?.id))
  const other = useMemo(() => (split && beside ? { ...beside, view: split.view } : null), [split, beside])
  if (!tab) return null
  if (!other || !split) return <ViewerFor key={tab.id} tab={tab} focused side="left" />
  const panes = split.side === "right" ? [tab, other] : [other, tab]
  return (
    <ResizablePanelGroup orientation="horizontal">
      {panes.map((t, i) => (
        <Fragment key={i}>
          {i > 0 && <ResizableHandle />}
          <ResizablePanel defaultSize="50%" minSize="20%">
            <Pane tab={t} focused={t === tab} right={i > 0} />
          </ResizablePanel>
        </Fragment>
      ))}
    </ResizablePanelGroup>
  )
}

/** Half of the split view: which document, and a way out. */
function Pane({ tab, focused, right }: { tab: Tab; focused: boolean; right: boolean }) {
  const tabs = useStore((s) => s.tabs)
  const ref = useSnapped<HTMLElement>()
  // Before the page itself reacts, so that a click lands in the pane it was meant for.
  const use = () => {
    // Two events in a row may both come before the next render.
    if (get().split?.side !== (right ? "right" : "left")) return
    endEditing()
    swapPanes()
  }
  return (
    <section ref={ref} aria-label={right ? "Right Pane" : "Left Pane"} data-focused={focused} className="flex h-full flex-col" onPointerDownCapture={use} onFocusCapture={use}>
      <header className="bg-sidebar grid h-[var(--bar)] shrink-0 grid-cols-[1.75rem_minmax(0,1fr)_1.75rem] items-center gap-2 border-b px-1">
        <FileText className={cn("size-3.5 justify-self-center", !focused && "text-muted-foreground")} aria-hidden />
        <Choice label="Document in This Pane" className={cn("w-full justify-center border-transparent bg-transparent!", !focused && "text-muted-foreground")} value={tab.id} onChange={(id) => set({ active: id })} options={tabs.map((t) => [t.id, t.doc.name] as const)} />
        <IconButton icon={X} label="Close This Pane" onClick={() => {
          const s = get()
          // The other document stays, at the place it was.
          if (s.split) swapPanes()
          set({ split: null })
        }} />
      </header>
      <div className="min-h-0 flex-1"><ViewerFor key={tab.id} tab={tab} focused={focused} side={right ? "right" : "left"} /></div>
    </section>
  )
}

function ViewerFor({ tab, focused, side }: { tab: Tab; focused: boolean; side: Side }) {
  const place = `${tab.id} ${side}`
  const inUse = useRef(focused)
  inUse.current = focused
  // The pane not in use keeps its own page and zoom.
  const patch = useCallback((view: Partial<View>) => {
    const { active, split } = get()
    if (inUse.current && active === tab.id) patchView(view, tab.id)
    else if (split?.id === tab.id) set({ split: { ...split, view: { ...split.view, ...view } } })
  }, [tab.id])
  const box = useRef<HTMLDivElement>(null)
  const anchor = useRef<Anchor | null>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [scroll, setScroll] = useState({ left: 0, top: 0 })
  const follow = (el: HTMLElement) => setScroll((s) => (s.left === el.scrollLeft && s.top === el.scrollTop ? s : { left: el.scrollLeft, top: el.scrollTop }))
  const tool = useStore((s) => s.tool)
  const paper = useStore((s) => s.prefs.paper)
  const { view, geometry } = tab
  const paged = view.mode === "single" || view.mode === "double"

  useLayoutEffect(() => {
    const el = box.current!
    return watchSize(el, (width, height) => setSize((s) => (s.width === width && s.height === height ? s : { width, height })))
  }, [])

  // Scrolling never changes the layout, so the zoom cannot change while reading.
  const shownPage = paged ? view.page : 0
  const ratio = useRatio()
  const layout = useMemo(
    () => computeLayout(geometry, view, size.width, size.height),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [geometry, view.mode, view.cover, view.zoom, view.fit, view.turns, shownPage, size, ratio],
  )
  useLayoutEffect(() => void (size.width && reportZoom(side, layout.zoom)), [side, layout.zoom, size.width])
  const live = useRef({ layout, view, paged })
  live.current = { layout, view, paged }

  /** A place in the window, counted from where the pages begin: the scroll bar has room kept on both sides. */
  const within = useCallback((x: number, y: number): [number, number] => {
    const el = box.current!
    const r = el.getBoundingClientRect()
    return [x - r.left - (el.offsetWidth - el.clientWidth) / 2, y - r.top]
  }, [])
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
    places.set(place, anchor.current)
  }, [place])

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
      // Splitting and joining the view moves a document between panes. A page chosen while
      // another document was in front wins over the old place.
      const known = [place, `${tab.id} left`, `${tab.id} right`].map((p) => places.get(p)).find((k) => k && Math.abs(k.page - view.page) < (paged ? 1 : 2))
      if (!known) return scrollTo(view.page)
      anchor.current = known
    }
    const a = anchor.current
    const p = a && layout.pages.find((p) => p.page === a.page)
    if (!a) return
    // Without scrolling, only the page being read is laid out.
    if (!p) return scrollTo(view.page)
    el.scrollLeft = p.x + a.fx * p.t.width - a.sx
    el.scrollTop = p.y + a.fy * p.t.height - a.sy
    follow(el)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [layout])

  const pointer = useRef<[number, number] | null>(null)
  useEffect(() => {
    const locate = (x: number, y: number) => {
      const el = box.current
      if (!el) return null
      const [sx, sy] = within(x, y)
      const [px, py] = [sx + el.scrollLeft, sy + el.scrollTop]
      const p = live.current.layout.pages.find((p) => px >= p.x && px <= p.x + p.w && py >= p.y && py <= p.y + p.h)
      return p ? { page: p.page, at: p.t.toUser([px - p.x, py - p.y]) } : null
    }
    setViewer(side, {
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
        capture(...(at ? within(at.x, at.y) : [el.clientWidth / 2, el.clientHeight / 2] as const))
        patch({ zoom, fit: "none" })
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
        patch({ zoom: clamp(live.current.layout.zoom * k, 0.05, 64), fit: "none" })
      },
      zoom: () => live.current.layout.zoom,
      hovered: () => pointer.current && locate(...pointer.current),
      locate,
      atEdge(dir) {
        const el = box.current
        return !el || (dir > 0 ? el.scrollTop + el.clientHeight >= el.scrollHeight - 2 : el.scrollTop <= 1)
      },
      toEnd: () => box.current?.scrollTo({ top: box.current.scrollHeight }),
      scrollBy: (dx, dy) => box.current?.scrollBy({ left: dx, top: dy }),
      focus: () => box.current?.focus({ preventScroll: true }),
      size: () => ({ width: box.current?.clientWidth ?? 0, height: box.current?.clientHeight ?? 0 }),
    })
    return () => setViewer(side, null)
  }, [scrollTo, capture, within, patch, side])

  const frame = useRef(0)
  const onScroll = () => {
    cancelAnimationFrame(frame.current)
    frame.current = requestAnimationFrame(() => {
      const el = box.current
      if (!el) return
      follow(el)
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
      if (current.page !== view.page && !sameRow) patch({ page: current.page })
    })
  }

  // Ctrl+wheel and touchpad pinch zoom around the pointer.
  useEffect(() => {
    const el = box.current!
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault()
        capture(...within(e.clientX, e.clientY))
        patch({ zoom: clamp(live.current.layout.zoom * Math.exp(-clamp(e.deltaY, -120, 120) / (Math.abs(e.deltaY) < 40 ? 100 : 500)), 0.05, 64), fit: "none" })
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
        if (!inUse.current) swapPanes()
        turnPage(e.deltaY > 0 ? 1 : -1, true)
      }
    }
    el.addEventListener("wheel", wheel, { passive: false })
    return () => el.removeEventListener("wheel", wheel)
  }, [capture, within, patch])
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
      // First, because deselecting a comment takes the box with its text away.
      endEditing()
      const t = activeTab()
      if (t && (t.selection || t.selected.length)) patchTab(t.id, { selection: null, selected: [] })
    }
  }
  const onPointerMove = (e: React.PointerEvent) => {
    pointer.current = [e.clientX, e.clientY]
    const p = pan.current
    if (p) box.current!.scrollTo({ left: p.left - (e.clientX - p.x), top: p.top - (e.clientY - p.y) })
  }

  const overscan = Math.max(400, size.height * 0.75)
  const shown: Placed[] = []
  if (size.width) {
    const from = firstVisible(layout, scroll.top - overscan)
    // The rows before and after are always there, so that turning the page finds it drawn.
    const above = firstVisible(layout, scroll.top) - (view.mode === "double-continuous" ? 2 : 1)
    let after = view.mode === "double-continuous" ? 2 : 1
    for (let i = Math.max(0, Math.min(from, above)); i < layout.pages.length; i++) {
      const p = layout.pages[i]
      if (p.y > scroll.top + size.height && after-- <= 0 && p.y > scroll.top + size.height + overscan) break
      shown.push(p)
    }
  }
  // The page a selection started on receives the pointer until the drag ends, and one that is
  // being typed on keeps its text.
  const editing = useStore((s) => s.editing?.page)
  const field = document.activeElement?.closest<HTMLElement>("[data-page]")
  const typing = field && box.current?.contains(field) ? Number(field.dataset.page) : undefined
  if (size.width)
    for (const page of [tab.selection?.anchor[0], focused ? editing : undefined, typing]) {
      const p = page != null && layout.pages.find((p) => p.page === page)
      if (p && !shown.includes(p)) shown.push(p)
    }
  // While nothing happens: the next zoom step both ways, and without scrolling the next page both ways.
  const hidden = useStore((s) => s.prefs.hide_annots)
  const onScreen = shown.filter((p) => p.y < scroll.top + size.height && p.y + p.h > scroll.top).map((p) => p.page).join()
  useEffect(() => {
    if (!focused || !onScreen) return
    const tickets: Ticket[] = []
    const timer = setTimeout(() => {
      const pages = onScreen.split(",").map(Number)
      const guess = (v: View, wanted: number[]) => {
        for (const p of computeLayout(geometry, v, size.width, size.height).pages) {
          if (!wanted.includes(p.page)) continue
          const { limited, ...look } = lookOf(p, v.turns, !hidden)
          if (!limited) tickets.push(requestRender(tab.doc.revision, { doc: tab.id, ...look }, LATER + 1))
        }
      }
      if (paged) for (const page of [Math.max(...pages) + 1, Math.min(...pages) - 1]) if (geometry[page]) guess({ ...view, page }, [page, page + 1, page - 1])
      for (const dir of [1, -1] as const) {
        const zoom = zoomAfter(layout.zoom, dir)
        if (zoom) guess({ ...view, zoom, fit: "none" }, pages)
      }
    }, 200)
    return () => {
      clearTimeout(timer)
      tickets.forEach((t) => t.cancel())
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [onScreen, layout, tab.doc.revision, hidden, focused])

  const mid = scroll.top + size.height / 2

  return (
    <PageMenu tab={tab}>
    <div
      ref={box}
      tabIndex={0}
      role="document"
      aria-label={tab.doc.name}
      data-testid="viewer"
      className={cn("bg-desk relative size-full overflow-auto outline-none", tool === "hand" && "cursor-grab active:cursor-grabbing", paper !== "normal" && `paper-${paper}`)}
      style={{ scrollBehavior: "auto", overflowAnchor: "none", scrollbarGutter: "stable both-edges" }}
      onScroll={onScroll}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerLeave={() => (pointer.current = null)}
      onPointerUp={() => (pan.current = null)}
      onPointerCancel={() => (pan.current = null)}
    >
      <div className="relative" style={{ width: layout.width, height: layout.height }}>
        {shown.map((p) => {
          const v = {
            left: Math.max(0, scroll.left - p.x),
            top: Math.max(0, scroll.top - p.y),
            right: Math.min(p.w, scroll.left + size.width - p.x),
            bottom: Math.min(p.h, scroll.top + size.height - p.y),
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
              w={p.w}
              h={p.h}
              visible={on ? v : null}
              // In steps, so that pages out of sight are left alone while scrolling.
              priority={on ? 0 : Math.ceil(Math.abs(p.y + p.h / 2 - mid) / size.height)}
              focused={focused}
            />
          )
        })}
      </div>
    </div>
    </PageMenu>
  )
}
