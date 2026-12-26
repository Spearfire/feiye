/** Page text on the client: hit testing and selection geometry. */
import { call } from "@/lib/host"
import type { Selection } from "@/lib/store"
import type { PageText, Point, Rect } from "@/lib/types"

const cache = new Map<string, PageText | Promise<PageText>>()
const MAX = 60

export function loadText(doc: number, revision: number, page: number): Promise<PageText> {
  const key = `${doc}:${revision}:${page}`
  const hit = cache.get(key)
  if (hit) return Promise.resolve(hit)
  const p = call<PageText>("page.text", { doc, page }).then(
    (t) => (cache.set(key, t), t),
    () => ({ text: [], boxes: [] }),
  )
  cache.set(key, p)
  if (cache.size > MAX) cache.delete(cache.keys().next().value!)
  return p
}
export function textNow(doc: number, revision: number, page: number): PageText | null {
  const hit = cache.get(`${doc}:${revision}:${page}`)
  return hit && !(hit instanceof Promise) ? hit : null
}

const isBreak = (c: string) => c === "\r" || c === "\n"
const isWord = (c: string) => /[\p{L}\p{N}_'’-]/u.test(c)

/** Character under or nearest to a point, with its distance in points. */
export function charAt(t: PageText, [x, y]: Point): { index: number; distance: number } | null {
  let best = -1
  let bestD = Infinity
  for (let i = 0; i < t.text.length; i++) {
    const x0 = t.boxes[i * 4]
    const y0 = t.boxes[i * 4 + 1]
    const x1 = t.boxes[i * 4 + 2]
    const y1 = t.boxes[i * 4 + 3]
    if (x1 <= x0) continue
    const dx = x < x0 ? x0 - x : x > x1 ? x - x1 : 0
    const dy = y < y0 ? y0 - y : y > y1 ? y - y1 : 0
    if (!dx && !dy) return { index: i, distance: 0 }
    // Staying on the same line matters more than being close sideways.
    const d = dx + dy * 4
    if (d < bestD) {
      bestD = d
      best = i
    }
  }
  return best < 0 ? null : { index: best, distance: bestD }
}
export function wordAt(t: PageText, i: number): [number, number] {
  if (!isWord(t.text[i] ?? "")) return [i, i + 1]
  let a = i
  let b = i + 1
  while (a > 0 && isWord(t.text[a - 1])) a--
  while (b < t.text.length && isWord(t.text[b])) b++
  return [a, b]
}
export function lineAt(t: PageText, i: number): [number, number] {
  let a = i
  let b = i + 1
  while (a > 0 && !isBreak(t.text[a - 1])) a--
  while (b < t.text.length && !isBreak(t.text[b])) b++
  return [a, b]
}

/** One rectangle per visual line. */
export function rangeRects(t: PageText, start: number, end: number): Rect[] {
  const out: Rect[] = []
  let fresh = true
  for (let i = start; i < Math.min(end, t.text.length); i++) {
    if (isBreak(t.text[i])) {
      fresh = true
      continue
    }
    const [x0, y0, x1, y1] = t.boxes.slice(i * 4, i * 4 + 4)
    if (x1 <= x0 || y1 <= y0) continue
    const l = out[out.length - 1]
    if (l && !fresh && l[1] < y1 && y0 < l[3]) {
      l[0] = Math.min(l[0], x0)
      l[1] = Math.min(l[1], y0)
      l[2] = Math.max(l[2], x1)
      l[3] = Math.max(l[3], y1)
    } else out.push([x0, y0, x1, y1])
    fresh = false
  }
  return out
}

/** Ordered start (inclusive) and end (exclusive). */
export function ordered(s: Selection): [[number, number], [number, number]] {
  const [a, b] = [s.anchor, s.focus]
  return a[0] < b[0] || (a[0] === b[0] && a[1] <= b[1]) ? [a, b] : [b, a]
}
/** Selected `[page, start, end]` ranges. `length` gives characters per page when known. */
export function ranges(s: Selection, length: (page: number) => number): [number, number, number][] {
  const [a, b] = ordered(s)
  const out: [number, number, number][] = []
  for (let p = a[0]; p <= b[0]; p++) {
    const from = p === a[0] ? a[1] : 0
    const to = p === b[0] ? b[1] : length(p)
    if (to > from) out.push([p, from, to])
  }
  return out
}
