import { CaseSensitive, ChevronDown, ChevronUp, Regex, WholeWord, X } from "lucide-react"
import { useEffect, useRef, useState } from "react"
import { EmptyNote, IconButton, TextInput } from "@/components/parts"
import { Progress } from "@/components/ui/progress"
import { clearSearch, show, startSearch, stepHit } from "@/lib/search"
import type { Tab } from "@/lib/store"
import { cn, plural } from "@/lib/utils"

const PAGE = 300

export function SearchPanel({ tab }: { tab: Tab }) {
  const s = tab.search
  const [text, setText] = useState(s.text)
  const [limit, setLimit] = useState(PAGE)
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => input.current?.focus(), [])
  useEffect(() => setText(s.text), [s.text])
  useEffect(() => {
    if (text === s.text) return
    const id = setTimeout(() => void startSearch({ text }), 250)
    return () => clearTimeout(id)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text])
  const toggle = (k: "match_case" | "whole_word" | "regex") => void startSearch({ text, [k]: !s[k] })
  let page = -1
  return (
    <>
      <div className="grid gap-2 border-b p-3">
        <div className="relative">
          <TextInput id="find" ref={input} placeholder="Find in document" value={text} className="pr-8" onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                if (text !== s.text) void startSearch({ text })
                else stepHit(e.shiftKey ? -1 : 1)
              }
              if (e.key === "Escape") clearSearch()
            }} />
          {text && (
            <button aria-label="Clear search" className="text-muted-foreground hover:text-foreground absolute inset-y-0 right-2" onClick={() => (setText(""), clearSearch())}>
              <X className="size-4" />
            </button>
          )}
        </div>
        <div className="flex items-center justify-between">
          <div className="flex gap-0.5">
            <IconButton icon={CaseSensitive} label="Match case" pressed={s.match_case} onClick={() => toggle("match_case")} />
            <IconButton icon={WholeWord} label="Whole words" pressed={s.whole_word} onClick={() => toggle("whole_word")} />
            <IconButton icon={Regex} label="Regular expression" pressed={s.regex} onClick={() => toggle("regex")} />
          </div>
          <span className="text-muted-foreground text-xs tabular-nums" data-testid="search-count">
            {s.hits.length ? `${s.current + 1} of ${s.hits.length.toLocaleString()}` : s.text && !s.running ? "No results" : ""}
          </span>
          <div className="flex gap-0.5">
            <IconButton icon={ChevronUp} label="Previous result" keys="Shift+F3" disabled={!s.hits.length} onClick={() => stepHit(-1)} />
            <IconButton icon={ChevronDown} label="Next result" keys="F3" disabled={!s.hits.length} onClick={() => stepHit(1)} />
          </div>
        </div>
        {s.running && tab.doc.page_count > 25 && <Progress className="h-1" value={(s.done / tab.doc.page_count) * 100} />}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-1.5" onScroll={(e) => {
        const el = e.currentTarget
        if (el.scrollTop + el.clientHeight > el.scrollHeight - 400 && limit < s.hits.length) setLimit((l) => l + PAGE)
      }}>
        {s.hits.slice(0, limit).map((h, i) => {
          const header = h.page !== page
          page = h.page
          return (
            <div key={i}>
              {header && <h3 className="text-muted-foreground px-2.5 pt-3 pb-1 text-xs font-medium">Page {h.page + 1}</h3>}
              <button onClick={() => show(i)} aria-current={i === s.current}
                className={cn("hover:bg-accent w-full rounded-md px-2.5 py-1.5 text-left text-[13px] leading-snug break-words", i === s.current && "bg-accent")}>
                <span className="text-muted-foreground">{h.before}</span>
                <mark className="bg-yellow-200 text-black">{h.text}</mark>
                <span className="text-muted-foreground">{h.after}</span>
              </button>
            </div>
          )
        })}
        {!s.text && <EmptyNote>Type a word or phrase. Results from every page appear here.</EmptyNote>}
        {s.text && !s.running && !s.hits.length && <EmptyNote>Nothing found for “{s.text}”. Scanned pages need text recognition first (Document menu).</EmptyNote>}
        {s.hits.length > 0 && !s.running && s.hits.length > limit && <p className="text-muted-foreground p-3 text-center text-xs">{plural(s.hits.length - limit, "more result")}</p>}
      </div>
    </>
  )
}
