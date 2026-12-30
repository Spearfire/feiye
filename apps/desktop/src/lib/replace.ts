import { toast } from "sonner"
import { attempt, refresh, settle, work } from "./docs"
import { show, startSearch } from "./search"
import { activeTab, tabById } from "./store"
import { formatPages, plural } from "./utils"

interface Replaced { replaced: number; missed: number; long: number[] }

export async function replaceHits(words: string, all: boolean) {
  await settle()
  const t = activeTab()
  const hit = t?.search.hits[t.search.current]
  if (!t || (!all && !hit)) return
  const { text, match_case, whole_word, regex } = t.search
  const out = await attempt(async () => {
    const out = await work<Replaced>("content.replace", { doc: t.id, query: { text, match_case, whole_word, regex }, with: words, only: all ? null : [hit!.page, hit!.start] })
    await refresh(t.id, undefined, false)
    return out
  })
  if (!out) return
  await startSearch({}, t.id, false)
  if (!all) {
    const { hits } = tabById(t.id)?.search ?? { hits: [] }
    const next = hits.findIndex((h) => h.page > hit!.page || (h.page === hit!.page && h.start >= hit!.start + words.length))
    show(Math.max(0, next), t.id)
  }
  const notes = [
    out.missed && `${plural(out.missed, "match", "matches")} could not be changed, because they run over two lines or are part of a picture.`,
    out.long.length && `Look at page ${formatPages(out.long)}. A line there is now longer than the rest.`,
  ].filter(Boolean).join(" ")
  if (all) toast.success(`${plural(out.replaced, "match", "matches")} replaced`, notes ? { description: notes } : undefined)
  else if (notes) toast.info(notes)
}
