import { useEffect, useRef, useState } from "react"
import { EmptyNote } from "@/components/parts"
import { Thumb } from "@/components/thumb"
import { PageTransform } from "@/lib/geometry"
import { snapDown, watchSize } from "@/lib/pixels"
import { useStore, type Tab } from "@/lib/store"
import type { Rect } from "@/lib/types"
import { useCompare, type ComparePage } from "./compare"

const TINT = { added: "#16a34a", removed: "#dc2626", changed: "#d97706" }

/** Older version left, this version right, page by page, with the differences marked. */
export function CompareView({ tab }: { tab: Tab }) {
  const result = useCompare()
  const other = useStore((s) => s.tabs.find((t) => t.id === result?.a))
  const ref = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(0)
  useEffect(() => {
    return watchSize(ref.current!, setWidth)
  }, [])
  const ready = result && other && result.b === tab.id
  const column = Math.max(160, snapDown((width - 72) / 2))
  return (
    <div ref={ref} className="bg-desk h-full overflow-y-auto" style={{ scrollbarGutter: "stable both-edges" }}>
      {!ready && <EmptyNote>Choose what to compare in the panel on the right. Differences appear here side by side.</EmptyNote>}
      {ready && width > 0 && (
        <>
          <header className="bg-desk/90 sticky top-0 z-10 flex justify-between px-6 py-3 text-center text-xs/relaxed font-medium backdrop-blur-sm">
            <span className="truncate" style={{ width: column }}>{other.doc.name}</span><span className="truncate" style={{ width: column }}>{tab.doc.name}</span>
          </header>
          {result.data.pages.map((p, i) => <Pair key={i} pair={p} a={other} b={tab} column={column} />)}
        </>
      )}
    </div>
  )
}
function Pair({ pair, a, b, column }: { pair: ComparePage; a: Tab; b: Tab; column: number }) {
  const ref = useRef<HTMLDivElement>(null)
  const [near, setNear] = useState(false)
  useEffect(() => {
    const io = new IntersectionObserver(([e]) => setNear(e.isIntersecting), { rootMargin: "800px" })
    io.observe(ref.current!)
    return () => io.disconnect()
  }, [])
  const side = (tab: Tab, page: number | null | undefined, which: "a_rects" | "b_rects") => {
    const geo = page == null ? null : tab.geometry[page]
    if (!geo) return <div data-side style={{ width: column }} className="text-muted-foreground grid min-h-24 place-items-center rounded-md border border-dashed text-xs">No matching page</div>
    const scale = column / geo.width
    const t = new PageTransform(geo, scale, 0)
    return (
      <div data-side className="relative" style={{ width: column, height: t.height }}>
        {near && <Thumb doc={tab.id} revision={tab.doc.revision} page={page!} geo={geo} box={Math.max(column, t.height)} space={column} />}
        {pair.changes.flatMap((c, i) => c[which].map((r: Rect, j) => (
          <span key={`${i}.${j}`} title={[c.a_text && `Was: ${c.a_text}`, c.b_text && `Now: ${c.b_text}`].filter(Boolean).join("\n")}
            className="absolute rounded-[2px]" style={{ ...t.box(r), background: `${TINT[c.kind]}33`, boxShadow: `0 0 0 1.5px ${TINT[c.kind]}` }} />
        )))}
      </div>
    )
  }
  return (
    <div ref={ref} data-mirror className="flex items-start justify-between px-6 pb-6">
      {side(a, pair.a, "a_rects")}
      {side(b, pair.b, "b_rects")}
    </div>
  )
}
