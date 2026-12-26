import { memo, useEffect, useRef, useState } from "react"
import type { PageTransform } from "@/lib/geometry"
import { requestRender, type Ticket } from "./render-queue"

/** Above this a page is drawn at reduced resolution with a sharp tile over the visible part. */
const MAX_BASE = 14_000_000

interface Props {
  doc: number
  revision: number
  page: number
  turns: number
  t: PageTransform
  /** Size of the paper in CSS px; whole physical pixels. */
  w: number
  h: number
  annotations: boolean
  /** Distance from the viewport in pages; 0 is on screen. */
  priority: number
  /** Visible part of this page in CSS px, or null when off screen. Only read at high zoom. */
  visible: { left: number; top: number; right: number; bottom: number } | null
}

export const PageCanvas = memo(function PageCanvas({ doc, revision, page, turns, t, w, h, annotations, priority, visible }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const tile = useRef<HTMLCanvasElement>(null)
  const drawn = useRef(false)
  const [failed, setFailed] = useState(false)
  const dpr = window.devicePixelRatio || 1
  const area = t.width * t.height * dpr * dpr
  const limited = area > MAX_BASE
  const full = t.scale * dpr
  // Exactly the pixels it covers, so nothing is stretched.
  const [pw, ph] = [Math.round(w * dpr), Math.round(h * dpr)]
  const scale = limited ? full * Math.sqrt(MAX_BASE / area) : full

  useEffect(() => {
    let ticket: Ticket | null = null
    let live = true
    // While zooming, the previous bitmap is stretched; wait for the gesture to settle.
    const timer = setTimeout(
      () => {
        ticket = requestRender(revision, { doc, page, scale, turns, annotations, ...(!limited && { tile: [0, 0, pw, ph] as const }) }, priority)
        void ticket.bitmap.then((b) => {
          const c = canvas.current
          if (!live || !c) return
          if (!b) return setFailed(!drawn.current)
          c.width = b.width
          c.height = b.height
          c.getContext("2d", { alpha: false })!.drawImage(b, 0, 0)
          drawn.current = true
          setFailed(false)
        })
      },
      drawn.current ? 50 : 0,
    )
    return () => {
      live = false
      clearTimeout(timer)
      ticket?.cancel()
    }
    // Priority only orders the queue; changing it must not restart a render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, revision, page, scale, turns, annotations, pw, ph])

  const [l, tp, r, b] = visible
    ? [Math.floor(visible.left * dpr), Math.floor(visible.top * dpr), Math.ceil(visible.right * dpr), Math.ceil(visible.bottom * dpr)]
    : [0, 0, 0, 0]
  const wantTile = limited && r > l && b > tp
  useEffect(() => {
    const c = tile.current
    if (!c) return
    if (!wantTile) {
      c.style.display = "none"
      return
    }
    let ticket: Ticket | null = null
    let live = true
    const timer = setTimeout(() => {
      ticket = requestRender(revision, { doc, page, scale: full, turns, annotations, tile: [l, tp, r - l, b - tp] }, -1)
      void ticket.bitmap.then((bmp) => {
        if (!live || !bmp) return
        c.width = bmp.width
        c.height = bmp.height
        c.getContext("2d", { alpha: false })!.drawImage(bmp, 0, 0)
        Object.assign(c.style, {
          display: "block", left: `${l / dpr}px`, top: `${tp / dpr}px`, width: `${(r - l) / dpr}px`, height: `${(b - tp) / dpr}px`,
        })
      })
    }, 90)
    return () => {
      live = false
      clearTimeout(timer)
      ticket?.cancel()
    }
  }, [doc, revision, page, full, turns, annotations, wantTile, l, tp, r, b, dpr])
  useEffect(() => {
    // A tile from another zoom level would sit in the wrong place.
    if (tile.current) tile.current.style.display = "none"
  }, [full, revision])

  return (
    <>
      <canvas ref={canvas} className="absolute inset-0 size-full bg-white" />
      <canvas ref={tile} className="absolute hidden" />
      {failed && (
        <div className="text-muted-foreground absolute inset-0 grid place-items-center text-sm">This page could not be displayed.</div>
      )}
    </>
  )
})
