import { useEffect, useState } from "react"
import type { PageTransform } from "@/lib/geometry"
import { call } from "@/lib/host"
import { get } from "@/lib/store"
import type { Measure, Point } from "@/lib/types"

const REACH = 10

export interface Snapped {
  at: Point
  kind: "corner" | "crossing" | "middle" | "line"
}
export async function snapped(doc: number, page: number, t: PageTransform, p: Point, e: { altKey: boolean }): Promise<Snapped | null> {
  if (!get().prefs.snap || e.altKey) return null
  const s = await call<Snapped | null>("measure.snap", { doc, page, at: t.toUser(p), reach: REACH / t.scale }).catch(() => null)
  return s && { ...s, at: t.toScreen(s.at) }
}

export function useMeasured(kind: string | null, points: Point[], measure: Measure, unit: number) {
  const [label, setLabel] = useState("")
  const asked = kind && JSON.stringify({ kind, points, measure, unit })
  useEffect(() => {
    if (!asked) return setLabel("")
    let live = true
    void call<string>("measure.label", JSON.parse(asked)).then((l) => live && setLabel(l), () => {})
    return () => {
      live = false
    }
  }, [asked])
  return label
}

export function SnapMark({ mark: { at: [x, y], kind } }: { mark: Snapped }) {
  const shape = {
    corner: `M${x - 5},${y - 5}h10v10h-10z`,
    crossing: `M${x - 5},${y - 5}l10,10m0,-10l-10,10`,
    middle: `M${x},${y - 6}l6,10h-12z`,
    line: `M${x},${y - 6}l6,6l-6,6l-6,-6z`,
  }[kind]
  return (
    <svg data-testid="snap" data-kind={kind} className="pointer-events-none absolute inset-0 size-full overflow-visible">
      <path d={shape} fill="none" className="stroke-marker" strokeWidth={2} />
    </svg>
  )
}
