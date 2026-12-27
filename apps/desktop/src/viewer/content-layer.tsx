import { memo, useEffect, useState } from "react"
import { toast } from "sonner"
import { attempt, change } from "@/lib/docs"
import { normRect, type PageTransform } from "@/lib/geometry"
import { call } from "@/lib/host"
import { patchTab, set, type Tab } from "@/lib/store"
import type { ContentObject, Point } from "@/lib/types"
import { cn } from "@/lib/utils"
import { endEditing } from "./api"
import { replacePicture } from "./page-menu"
import { useEscape } from "./use-escape"

/** Outlines existing text lines and pictures so they can be edited, moved or removed. */
export const ContentLayer = memo(function ContentLayer({ tab, page, t }: { tab: Tab; page: number; t: PageTransform }) {
  const [objects, setObjects] = useState<ContentObject[]>([])
  const [drag, setDrag] = useState<{ id: string; from: Point; to: Point } | null>(null)
  useEffect(() => {
    let live = true
    void attempt(() => call<ContentObject[]>("content.objects", { doc: tab.id, page })).then((o) => live && setObjects(o ?? []))
    return () => {
      live = false
    }
  }, [tab.id, tab.doc.revision, page])

  useEscape(!!drag, () => setDrag(null))
  const drop = async (o: ContentObject, e: React.PointerEvent) => {
    const d = drag && { ...drag, to: [e.clientX, e.clientY] as Point }
    setDrag(null)
    if (!d || Math.hypot(d.to[0] - d.from[0], d.to[1] - d.from[1]) < 4) return
    const [a, b] = [t.toUser(d.from), t.toUser(d.to)]
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]]
    await change("content.move", { page, id: o.id, rect: normRect([o.rect[0] + dx, o.rect[1] + dy], [o.rect[2] + dx, o.rect[3] + dy]) })
  }
  return objects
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
          style={{ ...b, left: b.left + (mine ? drag.to[0] - drag.from[0] : 0), top: b.top + (mine ? drag.to[1] - drag.from[1] : 0) }}
          onPointerDown={(e) => {
            if (e.button !== 0) return
            e.stopPropagation()
            if (!o.editable) return void toast.info(o.reason ?? "This item cannot be edited.")
            endEditing()
            patchTab(tab.id, { selected: [`content:${page}:${o.id}`] })
            e.currentTarget.setPointerCapture(e.pointerId)
            setDrag({ id: o.id, from: [e.clientX, e.clientY], to: [e.clientX, e.clientY] })
          }}
          onPointerMove={(e) => mine && setDrag({ ...drag, to: [e.clientX, e.clientY] })}
          onPointerUp={(e) => void drop(o, e)}
          onPointerCancel={() => setDrag(null)}
          onDoubleClick={() => {
            if (!o.editable) return
            if (o.kind === "text") set({ editing: { page, content: JSON.stringify(o) } })
            else void replacePicture(page, o.id)
          }}
        />
      )
    })
})
