import { useEffect, useLayoutEffect, useRef, useState } from "react"
import type { PageTransform } from "@/lib/geometry"
import { host } from "@/lib/host"
import type { Tab } from "@/lib/store"
import type { Annot, Point } from "@/lib/types"

/** What is being moved: comments and fields by their ids, or one piece of the page's own content. */
interface Item {
  ids?: string[]
  content?: string
}
/** Pictures of a part of the page: `f32 scale, i32 left, i32 top, u32 width, u32 height`, then pixels. */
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

/**
 * The thing itself follows the pointer: the page without it, and it alone on top. `patch` is a change
 * the engine draws at every step; `by` and `stretch` only move and scale the picture.
 */
export function Lifted({ tab, page, t, item, by = [0, 0], stretch = [1, 1], patch }: { tab: Tab; page: number; t: PageTransform; item: Item; by?: Point; stretch?: Point; patch?: Partial<Annot> }) {
  const hole = useRef<HTMLCanvasElement>(null)
  const float = useRef<HTMLCanvasElement>(null)
  const [ready, setReady] = useState(false)
  const dpr = window.devicePixelRatio || 1
  const args = { ...item, doc: tab.id, page, turns: tab.view.turns, scale: t.scale * dpr }
  /** The change to show next. Steps the engine has no time for are left out. */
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step])
  // Whole pixels, or the picture would blur while it moves.
  const [x, y] = by.map((v) => Math.round(v * dpr) / dpr)
  const look = "pointer-events-none absolute origin-top-left"
  return (
    <>
      <canvas ref={hole} data-lifted="hole" className={look} style={{ visibility: ready ? undefined : "hidden" }} />
      <canvas ref={float} data-lifted="float" className={look} style={{ visibility: ready ? undefined : "hidden", transform: `translate(${x}px, ${y}px) scale(${stretch.join()})` }} />
    </>
  )
}

/**
 * What was dropped stays where it is until the page shows it there: `hold` after the change is made,
 * and `release` runs once the picture of that revision is on the screen.
 */
export function useHold(shown: number, release: () => void) {
  const [until, setUntil] = useState<number | null>(null)
  useLayoutEffect(() => {
    if (until == null) return
    const done = () => {
      setUntil(null)
      release()
    }
    if (shown >= until) return done()
    // A page that cannot be drawn must not keep it up for ever.
    const late = setTimeout(done, 5000)
    return () => clearTimeout(late)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [until, shown])
  return setUntil
}