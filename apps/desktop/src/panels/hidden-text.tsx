import { ScanEye } from "lucide-react"
import { useState } from "react"
import { Section } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { Item } from "@/components/ui/item"
import { ScrollArea } from "@/components/ui/scroll-area"
import { checkHidden, useHidden, type Suspect } from "@/lib/hidden"
import { patchTab, type Tab } from "@/lib/store"
import { plural } from "@/lib/utils"
import { reveal } from "@/viewer/api"

const LIST = 100
const WHY: Record<Suspect["why"], string> = {
  invisible: "Drawn Invisibly", same_color: "Same Color as the Background", covered: "Covered or Cut Off", tiny: "Too Small to Read",
  outside: "Outside the Page", different: "Shows Something Else", link: "Misleading Link", instruction: "Speaks to an AI",
}

export function HiddenText({ tab }: { tab: Tab }) {
  const checked = useHidden((s) => (s.checked?.doc === tab.id ? s.checked : null))
  const [limit, setLimit] = useState(LIST)
  const stale = !!checked && checked.revision !== tab.doc.revision
  const list = checked?.suspects ?? []
  const show = ({ page, start, end, rects }: Suspect) => {
    if (page === null) return
    patchTab(tab.id, { selected: [], selection: { anchor: [page, start], focus: [page, end] } })
    if (rects[0]) reveal(page, rects[0])
  }
  let last: number | null | undefined
  return (
    <Section title="Hidden Text">
      <Button variant="outline" onClick={() => void checkHidden()}><ScanEye />{checked ? "Check Again" : "Check for Hidden Text"}</Button>
      {!checked && <FieldDescription>Finds text that you cannot see but programs and AI read, words that say something else than they show, and links that lead somewhere else than they say.</FieldDescription>}
      {stale && <FieldDescription>The document has changed since.</FieldDescription>}
      {checked && !stale && (
        <>
          <FieldDescription>{list.length ? `${plural(list.length, "suspicious place")} found. Click one to see where it is.` : "Nothing suspicious found. New tricks can still get past this check."}</FieldDescription>
          {!checked.compared && <FieldDescription>What the pages show could not be compared with what they say, because text recognition is not available on this PC.</FieldDescription>}
          {list.length > 0 && (
            <ScrollArea className="bg-background max-h-80 rounded-md border"><ul aria-label="Hidden Text" className="grid gap-1 p-1">
              {list.slice(0, limit).map((s, i) => {
                const first = s.page !== last
                last = s.page
                return (
                  <li key={i}>
                    {first && <h4 className="text-muted-foreground px-2 py-1 text-xs font-medium">{s.page === null ? "Not on a Page" : `Page ${s.page + 1}`}</h4>}
                    <Item asChild size="xs" className="hover:bg-muted border-0 px-2 py-1.5">
                      <button type="button" disabled={s.page === null} onClick={() => show(s)}>
                        <span className="grid min-w-0 gap-1 text-left leading-snug break-words">
                          <span className="font-medium">{WHY[s.why]}{s.instruction && s.why !== "instruction" && ", Speaks to an AI"}</span>
                          {s.shows !== null && <span className="text-muted-foreground">Shows: {s.shows}</span>}
                          <span className="text-muted-foreground line-clamp-4">{s.why === "link" ? "Goes to: " : s.shows !== null && "Says: "}{s.text}</span>
                        </span>
                      </button>
                    </Item>
                  </li>
                )
              })}
              {list.length > limit && <li><Button variant="ghost" className="w-full" onClick={() => setLimit(limit + LIST)}>Show More</Button></li>}
            </ul></ScrollArea>
          )}
        </>
      )}
    </Section>
  )
}
