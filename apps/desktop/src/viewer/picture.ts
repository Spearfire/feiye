import type { Placed } from "./layout"
import type { Look } from "./render-queue"

const MAX_BASE = 14_000_000

export function lookOf({ page, t, w, h }: Pick<Placed, "page" | "t" | "w" | "h">, turns: number, annotations: boolean): Look & { limited: boolean } {
  const dpr = window.devicePixelRatio || 1
  const area = t.width * t.height * dpr * dpr
  const limited = area > MAX_BASE
  const full = t.scale * dpr
  return {
    page, turns, annotations, limited,
    scale: limited ? full * Math.sqrt(MAX_BASE / area) : full,
    ...(!limited && { tile: [0, 0, Math.round(w * dpr), Math.round(h * dpr)] as const }),
  }
}
