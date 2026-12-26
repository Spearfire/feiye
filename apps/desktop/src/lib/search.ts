import { reveal } from "@/viewer/api"
import { CommandError, call } from "./host"
import { activeTab, emptySearch, patchTab, tabById, type Search } from "./store"
import type { SearchHit } from "./types"
import { toast } from "sonner"

let run = 0
/** Searches page by page, starting where the reader is, and shows results as they arrive. */
export async function startSearch(q: Partial<Pick<Search, "text" | "match_case" | "whole_word" | "regex">>) {
  const t = activeTab()
  if (!t) return
  const mine = ++run
  const search: Search = { ...emptySearch, ...pick(t.search), ...q, running: true }
  if (!search.text.trim()) return patchTab(t.id, { search: { ...search, running: false } })
  patchTab(t.id, { search })
  const count = t.doc.page_count
  const CHUNK = 25
  let hits: SearchHit[] = []
  try {
    for (let from = 0; from < count; from += CHUNK) {
      const found = await call<SearchHit[]>("search.pages", { doc: t.id, query: pick(search), from, to: from + CHUNK })
      if (mine !== run || !tabById(t.id)) return
      hits = [...hits, ...found]
      patchTab(t.id, (x) => {
        const first = x.search.current < 0 ? hits.findIndex((h) => h.page >= t.view.page) : x.search.current
        return { search: { ...x.search, hits, current: first, done: Math.min(count, from + CHUNK) } }
      })
      const now = tabById(t.id)!.search
      if (now.current >= 0 && found.length && hits.length === found.length) show(now.current)
      if (hits.length > 20_000) break
    }
  } catch (e) {
    if (e instanceof CommandError) toast.error(e.message)
  }
  patchTab(t.id, (x) => ({ search: { ...x.search, running: false, current: x.search.current < 0 && hits.length ? 0 : x.search.current } }))
  const end = tabById(t.id)?.search
  if (end?.current === 0) show(0)
}
const pick = (s: Search) => ({ text: s.text, match_case: s.match_case, whole_word: s.whole_word, regex: s.regex })

export function show(i: number) {
  const t = activeTab()
  const h = t?.search.hits[i]
  if (!t || !h) return
  patchTab(t.id, (x) => ({ search: { ...x.search, current: i } }))
  if (h.rects[0]) reveal(h.page, h.rects[0])
}
export function stepHit(dir: 1 | -1) {
  const s = activeTab()?.search
  if (s?.hits.length) show((s.current + dir + s.hits.length) % s.hits.length)
}
export function clearSearch() {
  run++
  const t = activeTab()
  if (t) patchTab(t.id, (x) => ({ search: { ...emptySearch, ...pick(x.search), text: "" } }))
}
