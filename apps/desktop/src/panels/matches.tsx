import { useEffect, useRef, useState } from "react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { FieldDescription } from "@/components/ui/field"
import { Item } from "@/components/ui/item"
import { ScrollArea } from "@/components/ui/scroll-area"
import { change } from "@/lib/docs"
import { quadOf } from "@/lib/geometry"
import { patchTab, type Tab } from "@/lib/store"
import type { Annot, NewAnnot, Rect, SearchHit } from "@/lib/types"
import { plural } from "@/lib/utils"
import { reveal } from "@/viewer/api"

/** Something found for redaction, and the mark on it. */
export interface Match {
  hit: SearchHit
  mark: string | null
}
const PAGE = 100

const marks = (tab: Tab) => tab.annots?.filter((a) => a.kind === "redact") ?? []
/** The mark that already lies on a match. Searching again must not mark the same words twice. */
function markOn(tab: Tab, { page, rects }: SearchHit) {
  const covers = (a: Annot, [x0, y0, x1, y1]: Rect) =>
    a.page === page && a.rect[0] <= (x0 + x1) / 2 && a.rect[2] >= (x0 + x1) / 2 && a.rect[1] <= (y0 + y1) / 2 && a.rect[3] >= (y0 + y1) / 2
  const on = rects.map((r) => marks(tab).find((a) => covers(a, r)))
  return on.every(Boolean) ? on[0]!.id : null
}
/** Marks what was found and is not marked yet. */
export async function markMatches(tab: Tab, hits: SearchHit[]): Promise<Match[]> {
  const list = hits.filter((h) => h.rects.length).map((hit) => ({ hit, mark: markOn(tab, hit) }))
  const open = list.filter((m) => !m.mark)
  const annots: NewAnnot[] = open.map(({ hit }) => ({ page: hit.page, kind: "redact", quads: hit.rects.map((r) => quadOf(r, tab.geometry[hit.page].rotate)), color: "#dc2626", fill: "#000000" }))
  const made = annots.length ? await change<Annot[]>("annot.add", { annots }) : []
  made?.forEach((a, i) => (open[i].mark = a.id))
  return list
}

/** Every match with the words around it. A click shows it on its page, the box takes its mark away or puts it back. */
export function Matches({ tab, list, onChange }: { tab: Tab; list: Match[]; onChange: (list: Match[]) => void }) {
  const [limit, setLimit] = useState(PAGE)
  const known = new Set(marks(tab).map((a) => a.id))
  const marked = (m: Match) => !!m.mark && known.has(m.mark)
  const toggle = async (m: Match, on: boolean) => {
    if (!on) return void (await change("annot.delete", { ids: [m.mark] }))
    const [again] = await markMatches(tab, [m.hit])
    onChange(list.map((x) => (x === m ? again : x)))
  }
  const show = (m: Match) => {
    patchTab(tab.id, { selected: marked(m) ? [m.mark!] : [], selection: null })
    reveal(m.hit.page, m.hit.rects[0])
  }
  // It opens below what was filled in, perhaps out of sight.
  const top = useRef<HTMLParagraphElement>(null)
  useEffect(() => void top.current?.scrollIntoView({ block: "start", behavior: "smooth" }), [])
  if (!list.length) return <FieldDescription>No matches found.</FieldDescription>
  let page = -1
  return (
    <>
      <FieldDescription ref={top} className="scroll-mt-4">{plural(list.length, "match", "matches")} found, {list.filter(marked).length.toLocaleString()} marked. Review them, then apply.</FieldDescription>
      <ScrollArea className="bg-background max-h-80 rounded-md border"><ul aria-label="Matches" className="grid gap-1 p-1">
        {list.slice(0, limit).map((m, i) => {
          const first = m.hit.page !== page
          page = m.hit.page
          return (
            <li key={i}>
              {first && <h4 className="text-muted-foreground px-2 py-1 text-xs font-medium">Page {page + 1}</h4>}
              <div className="flex items-start gap-1 pl-2">
                <Checkbox className="mt-2" aria-label={`Mark ${m.hit.text}`} checked={marked(m)} onCheckedChange={(v) => void toggle(m, v === true)} />
                <Item asChild size="xs" className="hover:bg-muted min-w-0 flex-1 border-0 px-2 py-1.5">
                  <button type="button" onClick={() => show(m)}>
                    <span className="min-w-0 text-left leading-snug break-words">
                      <span className="text-muted-foreground">{m.hit.before}</span><span className="font-medium">{m.hit.text}</span><span className="text-muted-foreground">{m.hit.after}</span>
                    </span>
                  </button>
                </Item>
              </div>
            </li>
          )
        })}
        {list.length > limit && <li><Button variant="ghost" className="w-full" onClick={() => setLimit(limit + PAGE)}>Show More</Button></li>}
      </ul></ScrollArea>
    </>
  )
}
