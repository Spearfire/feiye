import { Copy, Highlighter, Search, Strikethrough, Underline } from "lucide-react"
import { useEffect, useState } from "react"
import { Button } from "@/components/ui/button"
import { setPrefs } from "@/lib/docs"
import type { PageTransform } from "@/lib/geometry"
import { startSearch } from "@/lib/search"
import type { Tab } from "@/lib/store"
import type { PageText } from "@/lib/types"
import { clamp } from "@/lib/utils"
import { copySelection, markSelection, selectedText } from "./api"
import { ordered, rangeRects } from "./text"

/** Appears next to finished text selections with the things people do most. */
export function SelectionMenu({ tab, page, t, text }: { tab: Tab; page: number; t: PageTransform; text: PageText | null }) {
  const [settled, setSettled] = useState(false)
  const s = tab.selection
  useEffect(() => {
    setSettled(false)
    if (!s) return
    const show = () => setSettled(true)
    addEventListener("pointerup", show, { once: true })
    return () => removeEventListener("pointerup", show)
  }, [s])
  if (!s || !settled || !text) return null
  const [a, b] = ordered(s)
  if (b[0] !== page || (a[0] === b[0] && a[1] === b[1])) return null
  const rects = rangeRects(text, a[0] === page ? a[1] : 0, b[1])
  const last = rects[rects.length - 1]
  if (!last) return null
  const box = t.box(last)
  const below = box.top + box.height + 8
  const items = [
    { label: "Copy", icon: Copy, run: copySelection },
    { label: "Highlight", icon: Highlighter, run: () => markSelection("highlight") },
    { label: "Underline", icon: Underline, run: () => markSelection("underline") },
    { label: "Strike through", icon: Strikethrough, run: () => markSelection("strikeout") },
    {
      label: "Find in document", icon: Search,
      run: async () => {
        const q = (await selectedText()).replace(/\s+/g, " ").trim()
        setPrefs({ left: "search" })
        await startSearch({ text: q.slice(0, 200) })
      },
    },
  ]
  return (
    <div
      role="toolbar"
      aria-label="Selection"
      className="bg-popover absolute z-10 flex gap-0.5 rounded-lg border p-1 shadow-md"
      style={{ left: clamp(box.left + box.width / 2 - 90, 4, Math.max(4, t.width - 184)), top: below + 44 > t.height ? box.top - 48 : below, cursor: "default" }}
      onPointerDown={(e) => e.stopPropagation()}
    >
      {items.map((i) => (
        <Button key={i.label} variant="ghost" size="icon-sm" title={i.label} aria-label={i.label} onClick={() => void i.run()}>
          <i.icon />
        </Button>
      ))}
    </div>
  )
}
