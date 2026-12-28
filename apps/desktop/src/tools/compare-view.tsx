import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react"
import { Thumb } from "@/components/thumb"
import { CSS_PER_PT, PageTransform } from "@/lib/geometry"
import { snapDown, snapInside, watchSize } from "@/lib/pixels"
import { patchView, type Tab } from "@/lib/store"
import type { Rect } from "@/lib/types"
import { clamp } from "@/lib/utils"
import { reportZoom, setViewer, zoomTo } from "@/viewer/api"
import { goToDifference, TINT, useCompare, type ComparePage, type Difference, type useComparison } from "./compare"

const PAD = 24
const HEADER = 52

/**
 * The older version left, the newer one right, page by page, with the differences marked.
 * It answers to the toolbar and the keyboard like the ordinary view of a document.
 */
export function CompareView({ tab, pair: { result, a, b } }: { tab: Tab; pair: NonNullable<ReturnType<typeof useComparison>> }) {
  const box = useRef<HTMLDivElement>(null)
  const only = useCompare((s) => s.only)
  const current = useCompare((s) => s.current)
  const [size, setSize] = useState({ width: 0, height: 0 })
  useLayoutEffect(() => watchSize(box.current!, (width, height) => setSize({ width, height })), [])

  const { fit, turns, page: at } = tab.view
  const sizes = [...a.geometry, ...b.geometry].map((g) => (turns % 2 ? [g.height, g.width] : [g.width, g.height]))
  const [w, h] = [0, 1].map((i) => sizes.reduce((m, s) => Math.max(m, s[i]), 1) * CSS_PER_PT)
  const wide = Math.max(80, (size.width - 3 * PAD) / 2) / w
  const zoom = fit === "none" ? tab.view.zoom : fit === "width" ? wide : Math.min(wide, Math.max(160, size.height - HEADER - 2 * PAD) / h)
  const column = snapDown(w * zoom)
  const width = 2 * column + 3 * PAD
  const which = tab === a ? "a" : "b"

  const pairs = useCallback(() => [...box.current!.querySelectorAll<HTMLElement>("[data-pair]")], [])
  /** Shows a place on the page of a pair, or the top of it. */
  const show = useCallback((pair: number, y = 0) => {
    const el = box.current!.querySelector<HTMLElement>(`[data-pair="${pair}"]`)
    if (el) box.current!.scrollTo({ top: el.offsetTop + y - HEADER - (y ? size.height / 3 : 0) })
  }, [size.height])
  /** What was in the middle stays there when the size changes. */
  const middle = useRef<{ pair: string; share: number } | null>(null)
  const follow = () => {
    const el = box.current!
    const y = el.scrollTop + size.height / 2
    const now = pairs().findLast((p) => p.offsetTop <= y)
    if (!now) return
    middle.current = { pair: now.dataset.pair!, share: (y - now.offsetTop) / now.offsetHeight }
    const page = result.pages[Number(now.dataset.pair)][which]
    if (page != null && page !== at) patchView({ page }, tab.id)
  }
  useLayoutEffect(() => {
    reportZoom("left", zoom)
    const m = middle.current
    const el = m && box.current!.querySelector<HTMLElement>(`[data-pair="${m.pair}"]`)
    if (el) box.current!.scrollTop = el.offsetTop + m.share * el.offsetHeight - size.height / 2
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [zoom])

  useEffect(() => {
    const el = box.current!
    const pairOf = (page: number) => result.pages.findIndex((p) => p[which] === page)
    setViewer("left", {
      scrollTo: (page) => show(pairOf(page)),
      reveal: (page) => show(pairOf(page)),
      zoomTo: (zoom) => patchView({ zoom, fit: "none" }, tab.id),
      zoomToRect: () => {},
      zoom: () => zoom,
      locate: () => null,
      hovered: () => null,
      scrollBy: (left, top) => el.scrollBy({ left, top }),
      atEdge: (dir) => (dir > 0 ? el.scrollTop + el.clientHeight >= el.scrollHeight - 2 : el.scrollTop <= 1),
      toEnd: () => el.scrollTo({ top: el.scrollHeight }),
      focus: () => el.focus({ preventScroll: true }),
      size: () => ({ width: el.clientWidth, height: el.clientHeight }),
    })
    return () => setViewer("left", null)
  }, [show, result, which, tab.id, zoom])
  useEffect(() => {
    const el = box.current!
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return
      e.preventDefault()
      zoomTo(zoom * Math.exp(-clamp(e.deltaY, -120, 120) / 500))
    }
    el.addEventListener("wheel", wheel, { passive: false })
    return () => el.removeEventListener("wheel", wheel)
  }, [zoom])

  const ready = size.width > 0
  useEffect(() => {
    const d = result.list[current]
    if (!ready || !d) return
    const p = result.pages[d.pair]
    // The upper edge of what is marked, on whichever side has it.
    const tops = (["a", "b"] as const).flatMap((k) => {
      const geo = p[k] == null ? null : (k === "a" ? a : b).geometry[p[k]]
      return geo ? (d.change?.[`${k}_rects`] ?? []).map((r) => new PageTransform(geo, zoom * CSS_PER_PT, turns).box(r).top) : []
    })
    show(d.pair, tops.length ? Math.min(...tops) : 0)
    // Only when another difference is chosen, not when the size changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [result, current, ready, only])

  return (
    <div ref={box} data-testid="compare" tabIndex={0} role="document" aria-label={`${a.doc.name} and ${b.doc.name}`} onScroll={follow}
      className="bg-desk relative size-full overflow-auto outline-none" style={{ scrollbarGutter: "stable both-edges", overflowAnchor: "none" }}>
      {ready && (
        <div style={{ width, marginLeft: Math.max(0, snapDown((size.width - width) / 2)) }}>
          <header className="bg-desk sticky top-0 z-10 flex h-13 items-center justify-between px-6 text-center">
            {([["Older", a], ["Newer", b]] as const).map(([label, t]) => (
              <div key={label} data-side style={{ width: column }} className="text-xs">
                <p className="text-muted-foreground">{label}</p>
                <p className="truncate font-medium" title={t.doc.name}>{t.doc.name}</p>
              </div>
            ))}
          </header>
          {result.pages.map((p, i) => (only && p.a != null && p.b != null && !p.changes.length ? null : (
            <Pair key={i} index={i} pair={p} a={a} b={b} column={column} scale={zoom * CSS_PER_PT} turns={turns} current={result.list[current]} />
          )))}
        </div>
      )}
    </div>
  )
}

function Pair({ index, pair, a, b, column, scale, turns, current }: {
  index: number; pair: ComparePage; a: Tab; b: Tab; column: number; scale: number; turns: number; current?: Difference
}) {
  const ref = useRef<HTMLDivElement>(null)
  const [near, setNear] = useState(false)
  useEffect(() => {
    const io = new IntersectionObserver(([e]) => setNear(e.isIntersecting), { rootMargin: "800px" })
    io.observe(ref.current!)
    return () => io.disconnect()
  }, [])
  const side = (tab: Tab, page: number | null | undefined, which: "a_rects" | "b_rects") => {
    const geo = page == null ? null : tab.geometry[page]
    if (!geo) return <div data-side style={{ width: column }} className="text-muted-foreground grid min-h-24 place-items-center rounded-md border border-dashed text-xs">Not in This Version</div>
    const t = new PageTransform(geo, scale, turns)
    const alone = current?.pair === index && !current.change
    return (
      <div data-side className="flex justify-center" style={{ width: column }}>
        <div className="relative" style={{ width: snapInside(t.width, column), height: t.height, boxShadow: alone ? `0 0 0 3px ${TINT[current.kind]}` : undefined }}>
          {near && <Thumb doc={tab.id} revision={tab.doc.revision} page={page!} geo={geo} turns={turns} box={Math.max(t.width, t.height)} space={column} />}
          {near && pair.changes.flatMap((c, i) => c[which].map((r: Rect, j) => {
            const on = current?.change === c
            return (
              <span key={`${i}.${j}`} data-difference={on ? "current" : ""} title={[c.a_text && `Was: ${c.a_text}`, c.b_text && `Now: ${c.b_text}`].filter(Boolean).join("\n")}
                onClick={() => goToDifference(useCompare.getState().result!.list.findIndex((d) => d.change === c))}
                className="absolute cursor-pointer rounded-[2px]" style={{ ...t.box(r), background: `${TINT[c.kind]}${on ? "55" : "26"}`, boxShadow: `0 0 0 ${on ? 3 : 1}px ${TINT[c.kind]}` }} />
            )
          }))}
        </div>
      </div>
    )
  }
  return (
    <div ref={ref} data-pair={index} data-mirror className="flex items-start justify-between px-6 pb-6">
      {side(a, pair.a, "a_rects")}
      {side(b, pair.b, "b_rects")}
    </div>
  )
}
