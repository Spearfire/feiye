/** Saved signature pictures. Stored only in the app's own settings on this computer. */
import { call } from "@/lib/host"
import { attempt } from "@/lib/docs"
import { set } from "@/lib/store"

export interface SavedSignature {
  id: string
  kind: "signature" | "initials"
  /** Base64 PNG with transparency. */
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
/** Width / height of an image file. The web view cannot read local paths, so the engine opens it. */
export async function imageAspect(path: string): Promise<number | undefined> {
  try {
    const { width, height } = await call<{ width: number; height: number }>("image.size", { path })
    return width / height
  } catch {
    return undefined
  }
}
/** Crops a drawing to its ink and returns base64 PNG. */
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
