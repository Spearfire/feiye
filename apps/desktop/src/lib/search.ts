import { toast } from "sonner"
import { reveal, viewer } from "@/viewer/api"
import { CommandError, call } from "./host"
import { activeTab, emptySearch, get, patchTab, tabById, type Search } from "./store"
import type { SearchHit } from "./types"

type Query = Pick<Search, "text" | "match_case" | "whole_word" | "regex">
const pick = (s: Search): Query => ({ text: s.text, match_case: s.match_case, whole_word: s.whole_word, regex: s.regex })

/** Pages searched in one go. */
const CHUNK = 25
/** The search under way in each document. A new one takes over from the last. */
const latest = new Map<number, symbol>()

/** Searches page by page and shows results as they arrive, the first one after the reader's place. */
export async function startSearch(q: Partial<Query>, id = get().active, jump = true) {
  const t = id == null ? null : tabById(id)
  if (!t) return
  const mine = Symbol()
  latest.set(t.id, mine)
  const search: Search = { ...emptySearch, ...pick(t.search), ...q, running: true }
  if (!search.text.trim()) return patchTab(t.id, { search: { ...search, running: false } })
  patchTab(t.id, { search })
  const count = t.doc.page_count
  let hits: SearchHit[] = []
  /** Chooses where to start, once there is something to choose from. */
  const start = (i: number) => {
    if (i < 0 || tabById(t.id)!.search.current >= 0) return
    if (jump) show(i, t.id)
    else patchTab(t.id, (x) => ({ search: { ...x.search, current: i } }))
  }
  try {
    for (let from = 0; from < count && hits.length <= 20_000; from += CHUNK) {
      const found = await call<SearchHit[]>("search.pages", { doc: t.id, query: pick(search), from, to: from + CHUNK })
      if (latest.get(t.id) !== mine || !tabById(t.id)) return
      hits = [...hits, ...found]
      patchTab(t.id, (x) => ({ search: { ...x.search, hits, done: Math.min(count, from + CHUNK) } }))
      start(hits.findIndex((h) => h.page >= t.view.page))
    }
  } catch (e) {
    if (latest.get(t.id) !== mine || !tabById(t.id)) return
    if (e instanceof CommandError) toast.error(e.message)
  }
  patchTab(t.id, (x) => ({ search: { ...x.search, running: false } }))
  // Nothing from here to the end: go round to the first.
  if (hits.length) start(0)
}

export function show(i: number, id = get().active) {
  const t = id == null ? null : tabById(id)
  const h = t?.search.hits[i]
  if (!t || !h) return
  patchTab(t.id, (x) => ({ search: { ...x.search, current: i } }))
  if (h.rects[0] && t.id === get().active) reveal(h.page, h.rects[0])
}
export function stepHit(dir: 1 | -1) {
  const s = activeTab()?.search
  if (s?.hits.length) show((s.current + dir + s.hits.length) % s.hits.length)
}
export function clearSearch() {
  const t = activeTab()
  if (!t) return
  latest.delete(t.id)
  patchTab(t.id, (x) => ({ search: { ...emptySearch, ...pick(x.search), text: "" } }))
}
/** Leaves the search box for the document. */
export function leaveSearch() {
  clearSearch()
  viewer()?.focus()
}