import { memo, useEffect, useRef } from "react"
import { snap, snapInside, useRatio } from "@/lib/pixels"
import type { Geometry } from "@/lib/types"
import { LATER, requestRender } from "@/viewer/render-queue"
import { paint } from "@/viewer/unpack"

/** A page picture that fits inside a square of `box` px, and sits exactly central in `space` px of width. */
export const Thumb = memo(function Thumb({ doc, revision, page, geo, turns = 0, box, space = box }: { doc: number; revision: number; page: number; geo: Geometry; turns?: number; box: number; space?: number }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [w, h] = turns % 2 ? [geo.height, geo.width] : [geo.width, geo.height]
  const k = box / Math.max(w, h)
  const ratio = useRatio()
  const [width, height] = [snapInside(w * k, space, ratio), snap(h * k, ratio)]
  useEffect(() => {
    const ticket = requestRender(revision, { doc, page, scale: k * ratio, turns, annotations: true, tile: [0, 0, Math.round(width * ratio), Math.round(height * ratio)] }, LATER)
    let live = true
    void ticket.picture.then((b) => {
      if (live && b && ref.current) paint(b, ref.current)
    })
    return () => {
      live = false
      ticket.cancel()
    }
  }, [doc, revision, page, k, turns, ratio, width, height])
  return <canvas ref={ref} data-thumb className="bg-white object-contain shadow-[0_0_0_1px_var(--page-edge)]" style={{ width, height }} />
})
