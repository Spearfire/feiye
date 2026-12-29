import type { Color } from "./types"

/** Hue in degrees, saturation and brightness from 0 to 1. */
export interface Hsv {
  h: number
  s: number
  v: number
}

export function readHex(text: string): Color | null {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(text.trim())
  if (!m) return null
  const digits = m[1].length === 3 ? [...m[1]].map((c) => c + c).join("") : m[1]
  return `#${digits.toLowerCase()}`
}
export function fromHex(color: Color): Hsv {
  const n = parseInt((readHex(color) ?? "#000000").slice(1), 16)
  const [r, g, b] = [n >> 16, (n >> 8) & 255, n & 255].map((c) => c / 255)
  const v = Math.max(r, g, b)
  const d = v - Math.min(r, g, b)
  const h = !d ? 0 : v === r ? ((g - b) / d + 6) % 6 : v === g ? (b - r) / d + 2 : (r - g) / d + 4
  return { h: h * 60, s: v ? d / v : 0, v }
}
export function toHex({ h, s, v }: Hsv): Color {
  const part = (n: number) => {
    const k = (n + h / 60) % 6
    return Math.round((v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255).toString(16).padStart(2, "0")
  }
  return `#${part(5)}${part(3)}${part(1)}`
}
