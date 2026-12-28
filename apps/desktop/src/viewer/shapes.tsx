/** SVG outlines for annotations: used for hit areas, drag ghosts and drawing previews. */
import type { PageTransform } from "@/lib/geometry"
import type { Annot, Point } from "@/lib/types"

const pts = (t: PageTransform, p: Point[]) => p.map((q) => t.toScreen(q).map((v) => v.toFixed(1)).join(",")).join(" ")

export function hitShape(a: Annot, t: PageTransform, props: React.SVGProps<any>) {
  const line = { fill: "none", stroke: "transparent", strokeWidth: Math.max(12, a.width * t.scale + 6), pointerEvents: "stroke" as const }
  if (a.strokes?.length)
    return (
      <g {...props}>
        {a.strokes.map((s, i) => (
          <polyline key={i} points={pts(t, s)} {...line} strokeLinecap="round" />
        ))}
      </g>
    )
  if (a.quads?.length)
    return (
      <g {...props}>
        {a.quads.map(([tl, tr, bl, br], i) => (
          <polygon key={i} points={pts(t, [tl, tr, br, bl])} fill="transparent" />
        ))}
      </g>
    )
  const open = ["line", "arrow", "distance", "polyline", "perimeter", "angle"].includes(a.kind)
  if (a.points?.length && open)
    return (
      <g {...props}>
        <polyline points={pts(t, a.points)} {...line} />
      </g>
    )
  if (a.points?.length && a.kind !== "callout") return <polygon points={pts(t, a.points)} fill="transparent" stroke="transparent" strokeWidth={8} {...props} />
  const b = t.box(a.rect)
  return <rect x={b.left} y={b.top} width={Math.max(b.width, 8)} height={Math.max(b.height, 8)} fill="transparent" {...props} />
}

/** Scalloped outline through a closed polygon, in screen space. */
export function cloudPath(p: Point[], size = 12) {
  let d = ""
  for (let i = 0; i < p.length; i++) {
    const [a, b] = [p[i], p[(i + 1) % p.length]]
    const len = Math.hypot(b[0] - a[0], b[1] - a[1])
    const n = Math.max(1, Math.round(len / size))
    const r = (len / n) * 0.6
    if (!i) d += `M${a[0]},${a[1]}`
    for (let k = 1; k <= n; k++) d += `A${r},${r} 0 0 1 ${a[0] + ((b[0] - a[0]) * k) / n},${a[1] + ((b[1] - a[1]) * k) / n}`
  }
  return d
}
