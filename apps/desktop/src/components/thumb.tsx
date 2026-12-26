import { memo, useEffect, useRef } from "react"
import type { Geometry } from "@/lib/types"
import { requestRender } from "@/viewer/render-queue"

/** A page picture that fits inside a square of `box` px. */
export const Thumb = memo(function Thumb({ doc, revision, page, geo, turns = 0, box }: { doc: number; revision: number; page: number; geo: Geometry; turns?: number; box: number }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [w, h] = turns % 2 ? [geo.height, geo.width] : [geo.width, geo.height]
  const k = box / Math.max(w, h)
  useEffect(() => {
    const ticket = requestRender(revision, { doc, page, scale: k * (devicePixelRatio || 1), turns, annotations: true }, 5)
    let live = true
    void ticket.bitmap.then((b) => {
      const c = ref.current
      if (!live || !b || !c) return
      c.width = b.width
      c.height = b.height
      c.getContext("2d", { alpha: false })!.drawImage(b, 0, 0)
    })
    return () => {
      live = false
      ticket.cancel()
    }
  }, [doc, revision, page, k, turns])
  return <canvas ref={ref} className="bg-white shadow-[0_0_0_1px_var(--page-edge)]" style={{ width: w * k, height: h * k }} />
})
