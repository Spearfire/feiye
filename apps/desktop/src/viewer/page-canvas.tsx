import { memo, useEffect, useLayoutEffect, useRef, useState } from "react"
import type { PageTransform } from "@/lib/geometry"
import { lookOf } from "./picture"
import { pictureNow, requestRender, type Ticket } from "./render-queue"
import { paint } from "./unpack"

function useSettle(rest: number, free = 1) {
  const last = useRef<number[]>([])
  return () => {
    const now = performance.now()
    const quick = last.current.length === free && now - last.current[0] < rest * 3
    last.current = [...last.current, now].slice(-free)
    return quick ? rest : 0
  }
}

interface Props {
  doc: number
  revision: number
  page: number
  turns: number
  t: PageTransform
  w: number
  h: number
  annotations: boolean
  priority: number
  visible: { left: number; top: number; right: number; bottom: number } | null
  onShown: (revision: number) => void
}

export const PageCanvas = memo(function PageCanvas({ doc, revision, page, turns, t, w, h, annotations, priority, visible, onShown }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const tile = useRef<HTMLCanvasElement>(null)
  const drawn = useRef(false)
  const [failed, setFailed] = useState(false)
  const dpr = window.devicePixelRatio || 1
  const { limited, scale, tile: whole } = lookOf({ page, t, w, h }, turns, annotations)
  const full = t.scale * dpr
  const settle = useSettle(50)
  const settleTile = useSettle(90, 2)

  const asked = useRef<Ticket | null>(null)
  const rank = useRef(priority)
  const now = useRef({ rot: t.rot, revision, turns, w, h })
  now.current = { rot: t.rot, revision, turns, w, h }
  const lies = useRef(now.current)
  const align = () => {
    const { rot, w, h } = now.current
    const by = (rot - lies.current.rot + 360) % 360
    const [cw, ch] = by % 180 ? [h, w] : [w, h]
    Object.assign(canvas.current!.style, by
      ? { width: `${cw}px`, height: `${ch}px`, left: `${(w - cw) / 2}px`, top: `${(h - ch) / 2}px`, transform: `rotate(${by}deg)` }
      : { width: "", height: "", left: "", top: "", transform: "" })
  }
  useLayoutEffect(() => {
    if (lies.current.revision === revision && lies.current.turns === turns) lies.current = now.current
    align()
  }, [t.rot, revision, turns, w, h])
  const late = useRef<(() => void) | null>(null)
  useLayoutEffect(() => {
    rank.current = priority
    asked.current?.rank(priority)
    if (priority <= 0) late.current?.()
  }, [priority])

  useLayoutEffect(() => {
    const args = { doc, page, scale, turns, annotations, ...(whole && { tile: whole }) }
    const show = (b: ArrayBuffer) => {
      if (canvas.current) {
        paint(b, canvas.current)
        lies.current = now.current
        align()
        onShown(revision)
      }
      drawn.current = true
      setFailed(false)
    }
    const wait = drawn.current ? settle() : 0
    const ready = pictureNow(revision, args)
    if (ready) {
      if (rank.current <= 0) return show(ready)
      const put = (late.current = () => {
        late.current = null
        show(ready)
      })
      const timer = setTimeout(() => late.current === put && put(), 30)
      return () => {
        clearTimeout(timer)
        if (late.current === put) late.current = null
      }
    }
    let ticket: Ticket | null = null
    let live = true
    const draw = () => {
      ticket = asked.current = requestRender(revision, args, rank.current)
      void ticket.picture.then((b) => {
        if (!live) return
        if (b) show(b)
        else setFailed(!drawn.current)
      })
    }
    const timer = wait ? setTimeout(draw, wait) : void draw()
    return () => {
      live = false
      clearTimeout(timer)
      ticket?.cancel()
    }
  }, [doc, revision, page, scale, turns, annotations, whole?.[2], whole?.[3]])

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
    const draw = () => {
      ticket = requestRender(revision, { doc, page, scale: full, turns, annotations, tile: [l, tp, r - l, b - tp] }, -1)
      void ticket.picture.then((p) => {
        if (!live || !p) return
        paint(p, c)
        Object.assign(c.style, {
          display: "block", left: `${l / dpr}px`, top: `${tp / dpr}px`, width: `${(r - l) / dpr}px`, height: `${(b - tp) / dpr}px`,
        })
      })
    }
    const wait = settleTile()
    const timer = wait ? setTimeout(draw, wait) : void draw()
    return () => {
      live = false
      clearTimeout(timer)
      ticket?.cancel()
    }
  }, [doc, revision, page, full, turns, annotations, wantTile, l, tp, r, b, dpr])
  useEffect(() => {
    if (tile.current) tile.current.style.display = "none"
  }, [full, revision, turns])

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
