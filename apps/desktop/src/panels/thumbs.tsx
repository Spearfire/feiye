import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { Thumb } from "@/components/thumb"
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from "@/components/ui/context-menu"
import { pageLabel } from "@/lib/pages"
import { change } from "@/lib/docs"
import { useStore, type Tab } from "@/lib/store"
import { clamp, cn } from "@/lib/utils"
import { goTo } from "@/viewer/api"
import { PageItems } from "@/viewer/page-menu"

/** The panel less a scrollbar's width on either side. */
const INNER = 300 - 2 * 12
const BOX = 168
const ROW = BOX + 40

export function ThumbsPanel({ tab }: { tab: Tab }) {
  const ref = useRef<HTMLDivElement>(null)
  const [view, setView] = useState({ top: 0, height: 800 })
  useLayoutEffect(() => {
    const el = ref.current!
    const ro = new ResizeObserver(() => setView((v) => ({ ...v, height: el.clientHeight })))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  // Follow the reader without fighting their own scrolling.
  useEffect(() => {
    const el = ref.current!
    const top = tab.view.page * ROW
    if (top < el.scrollTop || top + ROW > el.scrollTop + el.clientHeight) el.scrollTo({ top: top - el.clientHeight / 2 + ROW / 2 })
  }, [tab.view.page])
  const movable = useStore((s) => s.prefs.drag_pages) && tab.doc.page_count > 1
  const [drag, setDrag] = useState<{ page: number; to: number } | null>(null)
  const moved = useRef(false)
  const grab = (page: number, e: React.PointerEvent) => {
    moved.current = false
    if (!movable || e.button) return
    const start = e.clientY
    let [y, to, frame] = [start, page, 0]
    const follow = () => {
      const el = ref.current
      if (!el) return stop()
      const r = el.getBoundingClientRect()
      const edge = y < r.top + 40 ? y - r.top - 40 : y > r.bottom - 40 ? y - r.bottom + 40 : 0
      if (edge) el.scrollBy(0, clamp(edge / 3, -16, 16))
      to = clamp(Math.round((y - r.top + el.scrollTop - 4) / ROW), 0, tab.doc.page_count)
      setDrag({ page, to })
      frame = requestAnimationFrame(follow)
    }
    const move = (ev: PointerEvent) => {
      y = ev.clientY
      if (moved.current || Math.abs(y - start) < 6) return
      moved.current = true
      follow()
    }
    const stop = () => {
      cancelAnimationFrame(frame)
      removeEventListener("pointermove", move)
      removeEventListener("pointerup", drop)
      removeEventListener("pointercancel", stop)
      removeEventListener("keydown", key, true)
      setDrag(null)
    }
    const drop = async () => {
      stop()
      if (!moved.current || to === page || to === page + 1) return
      if ((await change("page.move", { pages: [page], to })) !== undefined) goTo(to > page ? to - 1 : to)
    }
    const key = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape") return
      ev.stopPropagation()
      stop()
    }
    addEventListener("pointermove", move)
    addEventListener("pointerup", drop)
    addEventListener("pointercancel", stop)
    addEventListener("keydown", key, true)
  }
  const first = Math.max(0, Math.floor(view.top / ROW) - 2)
  const last = Math.min(tab.doc.page_count, Math.ceil((view.top + view.height) / ROW) + 2)
  return (
    <div ref={ref} className="min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable both-edges" }} onScroll={(e) => setView((v) => ({ ...v, top: (e.target as HTMLElement).scrollTop }))}>
      <div className="relative" style={{ height: tab.doc.page_count * ROW + 8 }}>
        {Array.from({ length: last - first }, (_, i) => first + i).map((p) => (
          <ContextMenu key={p}>
          <ContextMenuTrigger asChild>
          <button
            aria-label={`Page ${p + 1}`}
            aria-current={p === tab.view.page ? "page" : undefined}
            onPointerDown={(e) => grab(p, e)}
            onClick={() => moved.current || goTo(p)}
            className={cn("group absolute inset-x-0 flex flex-col items-center justify-end gap-2 pb-2 outline-none", drag?.page === p && "opacity-40")}
            style={{ top: p * ROW + 4, height: ROW }}
          >
            <span className={cn("rounded-sm ring-offset-2 ring-offset-sidebar group-hover:ring-2 group-hover:ring-ring/40 group-focus-visible:ring-2 group-focus-visible:ring-ring", p === tab.view.page && "ring-primary ring-2 group-hover:ring-primary")}>
              <Thumb doc={tab.id} revision={tab.doc.revision} page={p} geo={tab.geometry[p]} turns={tab.view.turns} box={BOX} space={INNER} />
            </span>
            <span className={cn("text-muted-foreground h-4 text-xs tabular-nums", p === tab.view.page && "text-foreground font-medium")}>{pageLabel(tab, p)}</span>
          </button>
          </ContextMenuTrigger>
          <ContextMenuContent className="min-w-52"><PageItems page={p} count={tab.doc.page_count} /></ContextMenuContent>
          </ContextMenu>
        ))}
        {drag && <span data-testid="drop-line" className="bg-primary pointer-events-none absolute inset-x-6 h-0.5 rounded" style={{ top: drag.to * ROW + 3 }} />}
      </div>
    </div>
  )
}
