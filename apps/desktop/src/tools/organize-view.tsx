import { CopyPlus, FileInput, FileOutput, Minus, Plus, RotateCcw, RotateCw, Trash2 } from "lucide-react"
import { snapDown, watchSize } from "@/lib/pixels"
import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { IconButton } from "@/components/parts"
import { Thumb } from "@/components/thumb"
import { Button } from "@/components/ui/button"
import { toggleRight, openDialog } from "@/lib/actions"
import { change } from "@/lib/docs"
import { deletePages, duplicatePages, pageLabel, rotatePages } from "@/lib/pages"
import type { Tab } from "@/lib/store"
import { clamp, cn, onEscape, plural } from "@/lib/utils"
import { goTo } from "@/viewer/api"
import { useSelectedPages } from "./page-selection"

const SIZES = [112, 152, 208, 288]

export function OrganizeView({ tab }: { tab: Tab }) {
  const ref = useRef<HTMLDivElement>(null)
  const [view, setView] = useState({ top: 0, width: 900, height: 700 })
  const [size, setSize] = useState(1)
  const picked = useSelectedPages((s) => (s.doc === tab.id ? s.pages : null)) ?? []
  const pick = (pages: number[]) => useSelectedPages.setState({ doc: tab.id, pages })
  const last = useRef(0)
  const [drop, setDrop] = useState<number | null>(null)
  const n = tab.doc.page_count

  useLayoutEffect(() => {
    const el = ref.current!
    return watchSize(el, (width, height) => setView((v) => ({ ...v, width, height })))
  }, [])
  useEffect(() => {
    if (picked.some((p) => p >= n)) pick(picked.filter((p) => p < n))
  }, [n])

  const box = SIZES[size]
  const cell = { w: box + 32, h: box + 56 }
  const cols = Math.max(1, Math.floor((view.width - 32) / cell.w))
  const left = snapDown((view.width - cols * cell.w) / 2)
  const rows = Math.ceil(n / cols)
  const from = Math.max(0, Math.floor((view.top - 16) / cell.h) - 1) * cols
  const to = Math.min(n, (Math.ceil((view.top + view.height) / cell.h) + 1) * cols)

  const click = (p: number, e: React.MouseEvent) => {
    if (e.shiftKey) {
      const [a, b] = [Math.min(last.current, p), Math.max(last.current, p)]
      pick([...new Set([...(e.ctrlKey ? picked : []), ...Array.from({ length: b - a + 1 }, (_, i) => a + i)])].sort((x, y) => x - y))
    } else {
      last.current = p
      if (e.ctrlKey || e.metaKey) pick(picked.includes(p) ? picked.filter((x) => x !== p) : [...picked, p].sort((x, y) => x - y))
      else pick([p])
    }
  }
  const drag = (p: number, e: React.PointerEvent) => {
    if (e.button || e.shiftKey || e.ctrlKey) return
    const start = [e.clientX, e.clientY]
    const moving = picked.includes(p) ? picked : [p]
    let at: number | null = null
    const move = (ev: PointerEvent) => {
      if (at == null && Math.hypot(ev.clientX - start[0], ev.clientY - start[1]) < 6) return
      const el = ref.current!
      const r = el.getBoundingClientRect()
      if (ev.clientY < r.top + 48) el.scrollBy(0, -16)
      if (ev.clientY > r.bottom - 48) el.scrollBy(0, 16)
      const row = clamp(Math.floor((ev.clientY - r.top + el.scrollTop - 16) / cell.h), 0, rows - 1)
      const col = clamp(Math.round((ev.clientX - r.left - left) / cell.w), 0, cols)
      at = clamp(row * cols + col, 0, n)
      setDrop(at)
    }
    const stop = () => {
      removeEventListener("pointermove", move)
      removeEventListener("pointerup", up)
      removeEventListener("pointercancel", stop)
      forget()
      setDrop(null)
    }
    const forget = onEscape(stop)
    const up = async () => {
      stop()
      if (at == null) return
      const start = at - moving.filter((x) => x < at!).length
      if (moving.every((x, i) => x === start + i)) return
      await change("page.move", { pages: moving, to: at })
      pick(moving.map((_, i) => start + i))
    }
    addEventListener("pointermove", move)
    addEventListener("pointerup", up)
    addEventListener("pointercancel", stop)
  }
  const none = !picked.length
  return (
    <div className="flex h-full flex-col">
      {/* In a narrow window the page tools get a row of their own. */}
      <header className="@container bg-background shrink-0 border-b" data-header>
        <div className="centre-line h-[calc(var(--bar)-var(--hair))] px-2 [--mid:188px] @max-[440px]:h-auto @max-[440px]:grid-cols-[1fr_auto]! @max-[440px]:py-1 @max-[440px]:gap-y-1" data-center-of="">
        <span className="text-muted-foreground min-w-0 truncate px-2 text-xs/relaxed">{none ? plural(n, "page") : `${picked.length.toLocaleString()} of ${n.toLocaleString()} selected`}</span>
        <div className="flex justify-center gap-1 @max-[440px]:order-last @max-[440px]:col-span-2 @max-[440px]:ml-[round(down,calc((100%-var(--mid))/2),var(--dot))] @max-[440px]:justify-self-start" data-center>
          <IconButton icon={RotateCcw} label="Rotate Left" disabled={none} onClick={() => void rotatePages(-90, picked)} />
          <IconButton icon={RotateCw} label="Rotate Right" disabled={none} onClick={() => void rotatePages(90, picked)} />
          <IconButton icon={CopyPlus} label="Duplicate" disabled={none} onClick={() => void duplicatePages(picked)} />
          <IconButton icon={FileInput} label="Insert Pages" onClick={() => openDialog({ kind: "insert" })} />
          <IconButton icon={FileOutput} label="Extract Pages" onClick={() => openDialog({ kind: "extract" })} />
          <IconButton icon={Trash2} label="Delete Pages" disabled={none} onClick={() => void deletePages(picked)} />
        </div>
        <div className="flex justify-end gap-1">
          <IconButton icon={Minus} label="Smaller" disabled={!size} onClick={() => setSize(size - 1)} />
          <IconButton icon={Plus} label="Larger" disabled={size === SIZES.length - 1} onClick={() => setSize(size + 1)} />
          <Button className="w-words" onClick={() => toggleRight("pages")}>Done</Button>
        </div>
        </div>
      </header>
      <div ref={ref} tabIndex={0} role="listbox" data-shortcuts aria-multiselectable aria-label="Pages" className="bg-desk relative min-h-0 flex-1 overflow-y-auto outline-none"
        style={{ scrollbarGutter: "stable both-edges" }} onScroll={(e) => { const top = e.currentTarget.scrollTop; setView((v) => ({ ...v, top })) }}
        onClick={(e) => e.target === e.currentTarget.firstChild && pick([])}
        onKeyDown={(e) => {
          if (e.key === "a" && e.ctrlKey) pick(Array.from({ length: n }, (_, i) => i))
          else if (e.key === "Delete" && !none) void deletePages(picked)
          else if (e.key === "Escape") pick([])
          else if (e.key.startsWith("Arrow")) {
            last.current = clamp(last.current + { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[e.key]!, 0, n - 1)
            pick([last.current])
            const top = 16 + Math.floor(last.current / cols) * cell.h
            const el = e.currentTarget
            if (top < el.scrollTop) el.scrollTop = top - 16
            if (top + cell.h > el.scrollTop + el.clientHeight) el.scrollTop = top + cell.h - el.clientHeight + 16
          } else return
          e.preventDefault()
          e.stopPropagation()
        }}>
        <div className="relative" style={{ height: rows * cell.h + 32 }}>
          {Array.from({ length: Math.max(0, to - from) }, (_, i) => from + i).map((p) => {
            const on = picked.includes(p)
            return (
              <div key={p} role="option" aria-selected={on} aria-label={`Page ${p + 1}`} onClick={(e) => click(p, e)} onPointerDown={(e) => drag(p, e)}
                onDoubleClick={() => (toggleRight("pages"), goTo(p))}
                className={cn("absolute flex flex-col items-center justify-center gap-2 rounded-lg", on ? "bg-primary/15" : "hover:bg-foreground/5")}
                style={{ left: left + (p % cols) * cell.w + 4, top: 16 + Math.floor(p / cols) * cell.h + 4, width: cell.w - 8, height: cell.h - 8 }}>
                <span className="flex items-center" style={{ height: box }}>
                  <span className={cn("rounded-[2px]", on && "ring-primary ring-2")}><Thumb doc={tab.id} revision={tab.doc.revision} page={p} geo={tab.geometry[p]} box={box} turns={tab.view.turns} /></span>
                </span>
                <span className={cn("text-muted-foreground text-xs tabular-nums", on && "text-primary font-semibold")}>{pageLabel(tab, p)}</span>
              </div>
            )
          })}
          {drop != null && (() => {
            const end = drop > 0 && drop % cols === 0 && drop === n
            const row = Math.floor((end ? drop - 1 : drop) / cols)
            const col = end ? cols : drop % cols
            return <span className="bg-primary pointer-events-none absolute w-0.5 rounded" style={{ left: left + col * cell.w - 1, top: 16 + row * cell.h + 8, height: cell.h - 16 }} />
          })()}
        </div>
      </div>
    </div>
  )
}
