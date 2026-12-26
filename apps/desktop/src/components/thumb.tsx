import { memo, useEffect, useRef } from "react"
import { snap, snapInside, useRatio } from "@/lib/pixels"
import type { Geometry } from "@/lib/types"
import { requestRender } from "@/viewer/render-queue"

/** A page picture that fits inside a square of `box` px, and sits exactly central in `space` px of width. */
export const Thumb = memo(function Thumb({ doc, revision, page, geo, turns = 0, box, space = box }: { doc: number; revision: number; page: number; geo: Geometry; turns?: number; box: number; space?: number }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [w, h] = turns % 2 ? [geo.height, geo.width] : [geo.width, geo.height]
  const k = box / Math.max(w, h)
  const ratio = useRatio()
  const [width, height] = [snapInside(w * k, space, ratio), snap(h * k, ratio)]
  useEffect(() => {
    const ticket = requestRender(revision, { doc, page, scale: k * ratio, turns, annotations: true, tile: [0, 0, Math.round(width * ratio), Math.round(height * ratio)] }, 5)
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
  }, [doc, revision, page, k, turns, ratio, width, height])
  return <canvas ref={ref} data-thumb className="bg-white shadow-[0_0_0_1px_var(--page-edge)]" style={{ width, height }} />
})
