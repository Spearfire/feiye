import { call } from "@/lib/host"
import { attempt } from "@/lib/docs"
import { set } from "@/lib/store"

export interface SavedSignature {
  id: string
  kind: "signature" | "initials"
  image: string
  aspect: number
}
export async function loadSignatures(): Promise<SavedSignature[]> {
  return ((await call<any>("settings.get").catch(() => ({}))).signatures as SavedSignature[]) ?? []
}
async function store(signatures: SavedSignature[]) {
  await attempt(() => call("settings.set", { signatures }))
  return signatures
}
export const addSignature = async (s: Omit<SavedSignature, "id">) => {
  const made = { ...s, id: crypto.randomUUID() }
  await store([...(await loadSignatures()), made])
  placeSignature(made)
}
export const removeSignature = async (id: string) => store((await loadSignatures()).filter((s) => s.id !== id))
export function placeSignature(s: SavedSignature) {
  set({ tool: s.kind, pending: { image_data: s.image, aspect: s.aspect } })
}
type Pen = [x: number, y: number, time: number]
/** The curves a drawn signature is made of. A quick stroke is a thinner one. */
export function curvesOf(strokes: Pen[][]) {
  return strokes.flatMap((s) => {
    if (s.length === 1) return [{ from: s[0], via: s[0], to: s[0], width: 8 }]
    return s.slice(1).map((d, i) => {
      const [a, b] = [s[Math.max(0, i - 1)], s[i]]
      const speed = Math.hypot(d[0] - b[0], d[1] - b[1]) / Math.max(1, d[2] - b[2])
      return { from: [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], via: b, to: [(b[0] + d[0]) / 2, (b[1] + d[1]) / 2], width: 9 - Math.min(5, speed * 0.8) }
    })
  })
}
/** Moves a signature so that its ink, not its points, is exactly in the middle. */
export function centered(strokes: Pen[][], width: number, height: number): Pen[][] {
  const curves = curvesOf(strokes)
  if (!curves.length) return strokes
  const [dx, dy] = [width, height].map((full, axis) => {
    const ends = curves.flatMap(({ from, via, to, width: w }) => {
      const [a, b, c] = [from[axis], via[axis], to[axis]]
      const turn = a - 2 * b + c && (a - b) / (a - 2 * b + c)
      const far = turn > 0 && turn < 1 ? (1 - turn) ** 2 * a + 2 * turn * (1 - turn) * b + turn ** 2 * c : a
      return [Math.min(a, c, far) - w / 2, Math.max(a, c, far) + w / 2]
    })
    return (full - ends.reduce((m, v) => Math.min(m, v)) - ends.reduce((m, v) => Math.max(m, v))) / 2
  })
  return strokes.map((s) => s.map(([x, y, time]) => [x + dx, y + dy, time]))
}
export async function imageAspect(path: string): Promise<number | undefined> {
  try {
    const { width, height } = await call<{ width: number; height: number }>("image.size", { path })
    return width / height
  } catch {
    return undefined
  }
}
export function trimmed(c: HTMLCanvasElement): { image: string; aspect: number } | null {
  const g = c.getContext("2d", { willReadFrequently: true })!
  const { data, width, height } = g.getImageData(0, 0, c.width, c.height)
  let [x0, y0, x1, y1] = [width, height, -1, -1]
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++)
      if (data[(y * width + x) * 4 + 3] > 8) {
        x0 = Math.min(x0, x)
        x1 = Math.max(x1, x)
        y0 = Math.min(y0, y)
        y1 = Math.max(y1, y)
      }
  if (x1 < x0) return null
  const [w, h] = [x1 - x0 + 1, y1 - y0 + 1]
  const out = document.createElement("canvas")
  out.width = w + 8
  out.height = h + 8
  out.getContext("2d")!.drawImage(c, x0, y0, w, h, 4, 4, w, h)
  return { image: out.toDataURL("image/png").split(",")[1], aspect: out.width / out.height }
}
