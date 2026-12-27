import { clsx, type ClassValue } from "clsx"
import { twMerge } from "tailwind-merge"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}
/** Runs something on the next Escape, which then does nothing else. Returns a way to stop waiting. */
export function onEscape(run: () => void) {
  const key = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return
    e.stopPropagation()
    run()
  }
  addEventListener("keydown", key, true)
  return () => removeEventListener("keydown", key, true)
}
export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))

/** The last part of a path. */
export const fileName = (path: string) => path.split(/[\\/]/).pop()!
/** A document's name without its ending. */
export const stem = (name: string) => name.replace(/\.pdf$/i, "")

export function formatBytes(n: number) {
  if (n < 1024) return `${n} B`
  const units = ["KB", "MB", "GB"]
  let v = n
  let i = -1
  do {
    v /= 1024
    i++
  } while (v >= 1024 && i < units.length - 1)
  return `${v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`
}
export function formatDate(iso?: string | null, time = true) {
  const d = iso ? new Date(iso) : null
  if (!d || Number.isNaN(d.getTime())) return iso ?? ""
  return d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: time ? "short" : undefined })
}
export const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`

/** "1-3, 7" -> [0,1,2,6]. Null when it cannot be read. */
export function parsePages(text: string, count: number): number[] | null {
  const out = new Set<number>()
  for (const part of text.split(/[,;]/).map((s) => s.trim())) {
    if (!part) continue
    const m = /^(\d+)?\s*(-)?\s*(\d+)?$/.exec(part)
    if (!m || (!m[1] && !m[3])) return null
    const from = m[1] ? +m[1] : 1
    const to = m[2] ? (m[3] ? +m[3] : count) : from
    if (from < 1 || to > count || from > to) return null
    for (let i = from; i <= to; i++) out.add(i - 1)
  }
  return out.size ? [...out].sort((a, b) => a - b) : null
}
/** [0,1,2,6] -> "1-3, 7" */
export function formatPages(pages: number[]) {
  const s = [...pages].sort((a, b) => a - b)
  const parts: string[] = []
  for (let i = 0; i < s.length; ) {
    let j = i
    while (s[j + 1] === s[j] + 1) j++
    parts.push(i === j ? `${s[i] + 1}` : `${s[i] + 1}-${s[j] + 1}`)
    i = j + 1
  }
  return parts.join(", ")
}
