import { memo, useEffect, useState } from "react"
import { toast } from "sonner"
import { attempt, change } from "@/lib/docs"
import { normRect, type PageTransform } from "@/lib/geometry"
import { call } from "@/lib/host"
import { patchTab, set, tabById, type Tab } from "@/lib/store"
import type { ContentObject, Point } from "@/lib/types"
import { cn } from "@/lib/utils"
import { endEditing } from "./api"
import { Lifted, useHold } from "./lifted"
import { replacePicture } from "./page-menu"
import { useEscape } from "./use-escape"

/** Outlines existing text lines and pictures so they can be edited, moved or removed. */
export const ContentLayer = memo(function ContentLayer({ tab, page, t, shown }: { tab: Tab; page: number; t: PageTransform; shown: number }) {
  const [{ objects, known }, setObjects] = useState<{ objects: ContentObject[]; known: number }>({ objects: [], known: 0 })
  const [drag, setDrag] = useState<{ id: string; from: Point; to: Point; dropped?: boolean } | null>(null)
  // It lands when both its picture and its frame are there.
  const hold = useHold(Math.min(shown, known), () => setDrag(null))
  useEffect(() => {
    let live = true
    void attempt(() => call<ContentObject[]>("content.objects", { doc: tab.id, page })).then((o) => live && setObjects({ objects: o ?? [], known: tab.doc.revision }))
    return () => {
      live = false
    }
  }, [tab.id, tab.doc.revision, page])

  useEscape(!!drag && !drag.dropped, () => setDrag(null))
  const by: Point = drag ? [drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]] : [0, 0]
  const drop = async (o: ContentObject, e: React.PointerEvent) => {
    if (!drag || drag.dropped) return
    const d = { ...drag, to: [e.clientX, e.clientY] as Point }
    if (Math.hypot(d.to[0] - d.from[0], d.to[1] - d.from[1]) < 4) return setDrag(null)
    setDrag({ ...d, dropped: true })
    const [a, b] = [t.toUser(d.from), t.toUser(d.to)]
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]]
    const done = await change<unknown>("content.move", { page, id: o.id, rect: normRect([o.rect[0] + dx, o.rect[1] + dy], [o.rect[2] + dx, o.rect[3] + dy]) })
    if (done === undefined) setDrag(null)
    else hold(tabById(tab.id)?.doc.revision ?? 0)
  }
  const frames = objects
    .filter((o) => o.kind !== "path")
    .map((o) => {
      const b = t.box(o.rect)
      const mine = drag?.id === o.id
      const chosen = tab.selected.includes(`content:${page}:${o.id}`)
      return (
        <div
          key={o.id}
          data-interactive
          data-content={o.kind}
          data-content-item={JSON.stringify(o)}
          title={o.editable ? undefined : (o.reason ?? "This item cannot be edited.")}
          className={cn(
            "absolute rounded-[2px] border border-dashed",
            o.editable ? "border-marker/60 hover:bg-marker/10 cursor-move" : "border-black/30 cursor-not-allowed",
            chosen && "border-marker bg-marker/10 border-solid",
          )}
          style={{ ...b, left: b.left + (mine ? by[0] : 0), top: b.top + (mine ? by[1] : 0) }}
          onPointerDown={(e) => {
            if (e.button !== 0) return
            e.stopPropagation()
            if (drag) return
            if (!o.editable) return void toast.info(o.reason ?? "This item cannot be edited.")
            endEditing()
            patchTab(tab.id, { selected: [`content:${page}:${o.id}`] })
            e.currentTarget.setPointerCapture(e.pointerId)
            setDrag({ id: o.id, from: [e.clientX, e.clientY], to: [e.clientX, e.clientY] })
          }}
          onPointerMove={(e) => mine && !drag.dropped && setDrag({ ...drag, to: [e.clientX, e.clientY] })}
          onPointerUp={(e) => void drop(o, e)}
          onPointerCancel={() => !drag?.dropped && setDrag(null)}
          onDoubleClick={() => {
            if (!o.editable) return
            if (o.kind === "text") set({ editing: { page, content: JSON.stringify(o) } })
            else void replacePicture(page, o.id)
          }}
        />
      )
    })
  return <>{drag && Math.hypot(...by) >= 4 && <Lifted tab={tab} page={page} t={t} item={{ content: drag.id }} by={by} />}{frames}</>
})
