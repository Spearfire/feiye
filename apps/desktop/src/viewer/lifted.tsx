import { useEffect, useLayoutEffect, useRef, useState } from "react"
import type { PageTransform } from "@/lib/geometry"
import { host } from "@/lib/host"
import type { Tab } from "@/lib/store"
import type { Annot, Point } from "@/lib/types"

interface Item {
  ids?: string[]
  content?: string
}
async function lift(args: Item & { doc: number; page: number; scale: number; turns: number; only?: boolean; patch?: Partial<Annot> }) {
  const b = await host.bytes("page.lift", args)
  const [head, size] = [new DataView(b), new Uint32Array(b, 12, 2)]
  return { scale: head.getFloat32(0, true), left: head.getInt32(4, true), top: head.getInt32(8, true), picture: new ImageData(new Uint8ClampedArray(b, 20), size[0], size[1]) }
}
function put(c: HTMLCanvasElement, p: Awaited<ReturnType<typeof lift>>, t: PageTransform) {
  const k = t.scale / p.scale
  c.width = p.picture.width
  c.height = p.picture.height
  c.getContext("2d")!.putImageData(p.picture, 0, 0)
  Object.assign(c.style, { left: `${p.left * k}px`, top: `${p.top * k}px`, width: `${c.width * k}px`, height: `${c.height * k}px` })
}

export function Lifted({ tab, page, t, item, by = [0, 0], stretch = [1, 1], patch }: { tab: Tab; page: number; t: PageTransform; item: Item; by?: Point; stretch?: Point; patch?: Partial<Annot> }) {
  const hole = useRef<HTMLCanvasElement>(null)
  const float = useRef<HTMLCanvasElement>(null)
  const [ready, setReady] = useState(false)
  const dpr = window.devicePixelRatio || 1
  const args = { ...item, doc: tab.id, page, turns: tab.view.turns, scale: t.scale * dpr }
  const next = useRef<string | null>(null)
  const busy = useRef(false)
  const live = useRef(true)
  useEffect(() => {
    live.current = true
    void Promise.all([lift(args), lift({ ...args, only: true })]).then(([under, over]) => {
      if (!live.current) return
      put(hole.current!, under, t)
      if (!next.current) put(float.current!, over, t)
      setReady(true)
    }, () => {})
    return () => void (live.current = false)
  }, [])
  const step = patch && JSON.stringify(patch)
  useLayoutEffect(() => {
    if (!step) return
    next.current = step
    if (busy.current) return
    busy.current = true
    void (async () => {
      for (let done = ""; live.current && next.current && next.current !== done; ) {
        done = next.current
        const p = await lift({ ...args, only: true, patch: JSON.parse(done) }).catch(() => null)
        if (p && live.current) put(float.current!, p, t)
      }
      busy.current = false
    })()
  }, [step])
  const [x, y] = by.map((v) => Math.round(v * dpr) / dpr)
  const look = "pointer-events-none absolute origin-top-left"
  return (
    <>
      <canvas ref={hole} data-lifted="hole" className={look} style={{ visibility: ready ? undefined : "hidden" }} />
      <canvas ref={float} data-lifted="float" className={look} style={{ visibility: ready ? undefined : "hidden", transform: `translate(${x}px, ${y}px) scale(${stretch.join()})` }} />
    </>
  )
}

export function useHold(shown: number, release: () => void) {
  const [until, setUntil] = useState<number | null>(null)
  useLayoutEffect(() => {
    if (until == null) return
    const done = () => {
      setUntil(null)
      release()
    }
    if (shown >= until) return done()
    const late = setTimeout(done, 5000)
    return () => clearTimeout(late)
  }, [until, shown])
  return setUntil
}