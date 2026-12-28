import type { Geometry, Point, Quad, Rect } from "./types"

/** CSS pixels per PDF point at 100%. */
export const CSS_PER_PT = 96 / 72

/** Maps raw PDF user space to CSS pixels on one displayed page, and back. */
export class PageTransform {
  readonly rot: number
  readonly width: number
  readonly height: number
  constructor(
    readonly geo: Geometry,
    /** CSS px per point. */
    readonly scale: number,
    turns: number,
  ) {
    this.rot = (((geo.rotate + turns * 90) % 360) + 360) % 360
    const [x0, y0, x1, y1] = geo.crop
    const [w, h] = [x1 - x0, y1 - y0]
    this.width = (this.rot % 180 ? h : w) * scale
    this.height = (this.rot % 180 ? w : h) * scale
  }
  toScreen([x, y]: Point): Point {
    const [x0, y0, x1, y1] = this.geo.crop
    const s = this.scale
    switch (this.rot) {
      case 90:
        return [(y - y0) * s, (x - x0) * s]
      case 180:
        return [(x1 - x) * s, (y - y0) * s]
      case 270:
        return [(y1 - y) * s, (x1 - x) * s]
      default:
        return [(x - x0) * s, (y1 - y) * s]
    }
  }
  toUser([px, py]: Point): Point {
    const [x0, y0, x1, y1] = this.geo.crop
    const [a, b] = [px / this.scale, py / this.scale]
    switch (this.rot) {
      case 90:
        return [x0 + b, y0 + a]
      case 180:
        return [x1 - a, y0 + b]
      case 270:
        return [x1 - b, y1 - a]
      default:
        return [x0 + a, y1 - b]
    }
  }
  /** -> CSS box. */
  box(r: Rect) {
    const [a, b] = [this.toScreen([r[0], r[1]]), this.toScreen([r[2], r[3]])]
    const left = Math.min(a[0], b[0])
    const top = Math.min(a[1], b[1])
    return { left, top, width: Math.abs(a[0] - b[0]), height: Math.abs(a[1] - b[1]) }
  }
  userRect(a: Point, b: Point): Rect {
    return normRect(this.toUser(a), this.toUser(b))
  }
}
export function normRect(a: Point, b: Point): Rect {
  return [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[0], b[0]), Math.max(a[1], b[1])]
}
export function boundsOf(points: Point[], pad = 0): Rect {
  const xs = points.map((p) => p[0])
  const ys = points.map((p) => p[1])
  return [Math.min(...xs) - pad, Math.min(...ys) - pad, Math.max(...xs) + pad, Math.max(...ys) + pad]
}
/** What a line or an outline measures, worded like the label the engine draws. */
export function measured(kind: "distance" | "perimeter" | "area", p: Point[], m: { scale: number; unit: string; precision: number }) {
  const next = (i: number) => p[(i + 1) % p.length]
  const sum = (f: (a: Point, b: Point) => number, n = p.length) => p.slice(0, n).reduce((s, a, i) => s + f(a, next(i)), 0)
  if (kind === "area") return `${(Math.abs(sum((a, b) => a[0] * b[1] - b[0] * a[1]) / 2) * m.scale ** 2).toFixed(m.precision)} ${m.unit}²`
  return `${(sum((a, b) => Math.hypot(b[0] - a[0], b[1] - a[1]), p.length - 1) * m.scale).toFixed(m.precision)} ${m.unit}`
}
/** Corners in the order the reader sees them, whatever the page rotation. */
export function quadOf(r: Rect, rot: number): Quad {
  const [x0, y0, x1, y1] = r
  const c: Quad = [[x0, y1], [x1, y1], [x0, y0], [x1, y0]]
  if (rot === 90) return [c[2], c[0], c[3], c[1]]
  if (rot === 180) return [c[3], c[2], c[1], c[0]]
  if (rot === 270) return [c[1], c[3], c[0], c[2]]
  return c
}
/** Stand-in until exact page boxes have been read. */
export const roughGeometry = ([w, h]: [number, number]): Geometry => ({ crop: [0, 0, w, h], rotate: 0, width: w, height: h })
