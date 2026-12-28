import { memo, useRef, useState } from "react"
import { change, setPrefs } from "@/lib/docs"
import { boundsOf, normRect, type PageTransform } from "@/lib/geometry"
import { patchTab, set, tabById, type Tab } from "@/lib/store"
import type { Annot, Point, Rect } from "@/lib/types"
import { clamp, cn } from "@/lib/utils"
import { endEditing } from "./api"
import { Lifted, useHold } from "./lifted"
import { useEscape } from "./use-escape"
import { hitShape } from "./shapes"
import { snapped } from "./snapping"

const RESIZABLE: Annot["kind"][] = ["textbox", "typewriter", "square", "circle", "stamp", "ink", "cloud", "polygon", "area", "callout"]
const VERTICES: Annot["kind"][] = ["line", "arrow", "distance", "polyline", "perimeter", "polygon", "area", "angle"]
const FIXED: Annot["kind"][] = ["highlight", "underline", "squiggly", "strikeout", "replace", "caret"]
const TEXT: Annot["kind"][] = ["textbox", "typewriter", "callout"]

type Drag = {
  from: Point
  to: Point
  /** As they were when it began. */
  items: Annot[]
  /** Further than a click that slips. */
  moved?: boolean
  /** Let go, and on its way into the document. */
  dropped?: boolean
} & ({ kind: "move" } | { kind: "vertex"; index: number } | { kind: "resize"; h: [number, number] })
type Patch = Partial<Pick<Annot, "rect" | "points">>

export const AnnotLayer = memo(function AnnotLayer({ tab, page, t, interactive, shown }: { tab: Tab; page: number; t: PageTransform; interactive: boolean; shown: number }) {
  const svg = useRef<SVGSVGElement>(null)
  const [drag, setDrag] = useState<Drag | null>(null)
  const click = useRef({ id: "", time: 0 })
  const hold = useHold(shown, () => setDrag(null))
  useEscape(!!drag && !drag.dropped, () => setDrag(null))
  const list = tab.annots?.filter((a) => a.page === page && !a.hidden && !a.reply_to) ?? []
  const chosen = drag?.items ?? list.filter((a) => tab.selected.includes(a.id))
  if (!list.length) return null

  const at = (e: React.PointerEvent): Point => {
    const r = svg.current!.getBoundingClientRect()
    return [e.clientX - r.left, e.clientY - r.top]
  }
  const select = (a: Annot, e: React.PointerEvent) => {
    if (e.button !== 0) return
    e.stopPropagation()
    const add = e.shiftKey || e.ctrlKey
    const selected = add
      ? tab.selected.includes(a.id)
        ? tab.selected.filter((s) => s !== a.id)
        : [...tab.selected, a.id]
      : tab.selected.includes(a.id)
        ? tab.selected
        : [a.id]
    endEditing()
    patchTab(tab.id, { selected, selection: null })
    // Dragging captures the pointer, which would swallow the browser's own double click.
    const again = click.current.id === a.id && performance.now() - click.current.time < 400
    click.current = { id: again ? "" : a.id, time: performance.now() }
    if (again && !add) {
      if (TEXT.includes(a.kind) && a.editable && !a.locked) set({ editing: { page, annot: a.id } })
      else setPrefs({ left: "comments" })
      return
    }
    const items = list.filter((a) => selected.includes(a.id) && !a.locked && a.editable && !FIXED.includes(a.kind))
    if (items.some((i) => i.id === a.id)) start({ kind: "move", from: at(e), to: at(e), items }, e)
  }
  const start = (d: Drag, e: React.PointerEvent) => {
    // The last one has to land first.
    if (e.button || drag) return
    e.stopPropagation()
    svg.current!.setPointerCapture(e.pointerId)
    setDrag(d)
  }
  const resized = (a: Annot, d: Extract<Drag, { kind: "resize" }>): Rect => {
    const b = t.box(a.rect)
    let [l, tp, r, bt] = [b.left, b.top, b.left + b.width, b.top + b.height]
    const [dx, dy] = [d.to[0] - d.from[0], d.to[1] - d.from[1]]
    if (d.h[0] < 0) l = Math.min(l + dx, r - 6)
    if (d.h[0] > 0) r = Math.max(r + dx, l + 6)
    if (d.h[1] < 0) tp = Math.min(tp + dy, bt - 6)
    if (d.h[1] > 0) bt = Math.max(bt + dy, tp + 6)
    // Pictures keep their proportions from the corners.
    if (a.kind === "stamp" && d.h[0] && d.h[1]) {
      const k = Math.max((r - l) / b.width, (bt - tp) / b.height)
      const [w, h] = [b.width * k, b.height * k]
      if (d.h[0] < 0) l = r - w
      else r = l + w
      if (d.h[1] < 0) tp = bt - h
      else bt = tp + h
    }
    return normRect(t.toUser([l, tp]), t.toUser([r, bt]))
  }
  /** Keeps what is dragged on its page. */
  const limited = (d: Drag, to: Point): Point => {
    if (d.kind !== "move") return [clamp(to[0], 0, t.width), clamp(to[1], 0, t.height)]
    const boxes = d.items.map((a) => t.box(a.rect))
    const axis = (i: 0 | 1, lo: number, hi: number, full: number) => (hi - lo > full ? to[i] : clamp(to[i], d.from[i] - lo, d.from[i] + full - hi))
    return [
      axis(0, Math.min(...boxes.map((b) => b.left)), Math.max(...boxes.map((b) => b.left + b.width)), t.width),
      axis(1, Math.min(...boxes.map((b) => b.top)), Math.max(...boxes.map((b) => b.top + b.height)), t.height),
    ]
  }
  /** What a drag of a handle makes of the comment. */
  const patchOf = (d: Drag): Patch | undefined => {
    const [a] = d.items
    if (d.kind === "resize") return { rect: resized(a, d) }
    if (d.kind === "move") return
    const points = a.points!.map((p, i) => (i === d.index ? t.toUser(d.to) : p))
    return { points, rect: boundsOf(points, a.width * 4) }
  }
  const moving = (d: Drag, e: React.PointerEvent): Drag => {
    const to = limited(d, at(e))
    return { ...d, to, moved: d.moved || Math.hypot(to[0] - d.from[0], to[1] - d.from[1]) >= 3 }
  }
  const finish = async (e: React.PointerEvent) => {
    if (!drag || drag.dropped) return
    // The last movement may not have been drawn yet.
    const d = moving(drag, e)
    if (!d.moved) return setDrag(null)
    setDrag({ ...d, dropped: true })
    if (d.kind === "vertex" && d.items[0].measure) d.to = (await snapped(tab.id, page, t, d.to, e))?.at ?? d.to
    const [a, b] = [t.toUser(d.from), t.toUser(d.to)]
    const ids = d.items.map((i) => i.id)
    const done = await (d.kind === "move" ? change<unknown>("annot.move", { ids, dx: b[0] - a[0], dy: b[1] - a[1] }) : change<unknown>("annot.update", { ids, patch: patchOf(d) }))
    if (done === undefined) setDrag(null)
    else hold(tabById(tab.id)?.doc.revision ?? 0)
  }

  const one = chosen.length === 1 ? chosen[0] : null
  const canEdit = one && one.editable && !one.locked && interactive
  const handle = "fill-white stroke-marker"
  const [dx, dy] = drag?.kind === "move" ? [drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]] : [0, 0]
  const patch = drag?.moved ? patchOf(drag) : undefined
  const now = (a: Annot) => (patch ? { ...a, ...patch } : a)
  return (
    <>
    {drag?.moved && <Lifted tab={tab} page={page} t={t} item={{ ids: drag.items.map((a) => a.id) }} by={[dx, dy]} patch={patch} />}
    <svg
      ref={svg}
      data-testid="annots"
      className="pointer-events-none absolute inset-0 size-full overflow-visible"
      onPointerMove={(e) => drag && !drag.dropped && setDrag(moving(drag, e))}
      onPointerUp={(e) => void finish(e)}
      onPointerCancel={() => drag && !drag.dropped && setDrag(null)}
    >
      <g className={cn(interactive && "pointer-events-auto")}>
        {interactive &&
          list.map((a) => (
            <g
              key={a.id}
              data-interactive
              data-annot={a.id}
              data-kind={a.kind}
              className="cursor-pointer"
              onPointerDown={(e) => select(a, e)}
            >
              {hitShape(a, t, {})}
              {(a.contents || a.author) && <title>{[a.author, a.contents].filter(Boolean).join("\n")}</title>}
            </g>
          ))}
      </g>
      {drag?.kind !== "vertex" && chosen.map((a) => {
        const b = t.box(now(a).rect)
        return (
          <rect
            key={a.id}
            x={b.left - 3 + dx}
            y={b.top - 3 + dy}
            width={b.width + 6}
            height={b.height + 6}
            rx={3}
            fill="none"
            className="stroke-marker"
            strokeWidth={1.25}
          />
        )
      })}
      {canEdit && VERTICES.includes(one.kind) && one.points && (
        <g className="pointer-events-auto" data-interactive data-handles-of={one.id}>
          {now(one).points!.map((p, i) => {
            const [x, y] = t.toScreen(p).map((v, k) => v + [dx, dy][k])
            return (
              <circle key={i} cx={x} cy={y} r={4.5} className={cn(handle, "cursor-move")} strokeWidth={1.5}
                onPointerDown={(e) => start({ kind: "vertex", index: i, from: at(e), to: at(e), items: [one] }, e)} />
            )
          })}
        </g>
      )}
      {canEdit && RESIZABLE.includes(one.kind) && !VERTICES.includes(one.kind) && !drag && (
        <g className="pointer-events-auto" data-interactive data-handles-of={one.id}>
          {([[-1, -1], [0, -1], [1, -1], [-1, 0], [1, 0], [-1, 1], [0, 1], [1, 1]] as [number, number][]).filter((h) => one.kind !== "stamp" || (h[0] && h[1])).map((h) => {
            const b = t.box(one.rect)
            const x = b.left - 3 + ((h[0] + 1) / 2) * (b.width + 6)
            const y = b.top - 3 + ((h[1] + 1) / 2) * (b.height + 6)
            const cursor = h[0] && h[1] ? (h[0] === h[1] ? "nwse-resize" : "nesw-resize") : h[0] ? "ew-resize" : "ns-resize"
            return (
              <rect key={h.join()} data-handle={h.join()} x={x - 4} y={y - 4} width={8} height={8} rx={2} className={handle} strokeWidth={1.5} style={{ cursor }}
                onPointerDown={(e) => start({ kind: "resize", h, from: at(e), to: at(e), items: [one] }, e)} />
            )
          })}
        </g>
      )}
    </svg>
    </>
  )
})
