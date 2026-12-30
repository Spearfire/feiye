import { ScrollArea } from "@/components/ui/scroll-area"
import { CaseSensitive, ChevronDown, ChevronUp, Regex, Replace, Search, WholeWord, X } from "lucide-react"
import { useEffect, useRef, useState } from "react"
import { EmptyNote, IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group"
import { Item } from "@/components/ui/item"
import { Progress } from "@/components/ui/progress"
import { useKey } from "@/lib/shortcuts"
import { replaceHits } from "@/lib/replace"
import { clearSearch, leaveSearch, show, startSearch, stepHit } from "@/lib/search"
import { set, useStore, type Tab } from "@/lib/store"
import type { SearchOptions } from "@/lib/types"
import { cn, plural } from "@/lib/utils"

const PAGE = 300

export function SearchToggles({ value, onToggle }: { value: SearchOptions; onToggle: (k: keyof SearchOptions) => void }) {
  return (
    <div className="flex gap-1">
      <IconButton icon={CaseSensitive} label="Match Case" pressed={value.match_case} onClick={() => onToggle("match_case")} />
      <IconButton icon={WholeWord} label="Whole Words" pressed={value.whole_word} onClick={() => onToggle("whole_word")} />
      <IconButton icon={Regex} label="Regular Expression" pressed={value.regex} onClick={() => onToggle("regex")} />
    </div>
  )
}

export function SearchPanel({ tab }: { tab: Tab }) {
  const [next, previous, replaceKey] = [useKey("edit.find_next"), useKey("edit.find_prev"), useKey("edit.replace")]
  const s = tab.search
  const [text, setText] = useState(s.text)
  const [limit, setLimit] = useState(PAGE)
  const replacing = useStore((s) => s.replacing)
  const [words, setWords] = useState("")
  const [busy, setBusy] = useState(false)
  const replace = async (all: boolean) => {
    if (busy || !s.hits.length || s.running) return
    setBusy(true)
    await replaceHits(words, all).finally(() => setBusy(false))
  }
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => input.current?.focus(), [])
  useEffect(() => setText(s.text), [s.text])
  useEffect(() => {
    if (text === s.text) return
    const id = setTimeout(() => void startSearch({ text }), 250)
    return () => clearTimeout(id)
  }, [text])
  let page = -1
  return (
    <>
      <div className="grid gap-2 border-b p-4">
        <InputGroup>
          <InputGroupAddon><Search /></InputGroupAddon>
          <InputGroupInput id="find" ref={input} placeholder="Find in Document" value={text} onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                if (text !== s.text) void startSearch({ text })
                else stepHit(e.shiftKey ? -1 : 1)
              }
              if (e.key === "Escape") {
                setText("")
                leaveSearch()
              }
            }} />
          {text && <InputGroupAddon align="inline-end"><InputGroupButton size="icon-xs" aria-label="Clear Search" onClick={() => (setText(""), clearSearch())}><X /></InputGroupButton></InputGroupAddon>}
        </InputGroup>
        <div className="grid grid-cols-[1fr_auto_1fr] items-center">
          <SearchToggles value={s} onToggle={(k) => void startSearch({ text, [k]: !s[k] })} />
          <span className="text-muted-foreground text-xs tabular-nums" data-testid="search-count">
            {s.hits.length ? `${s.current + 1} of ${s.hits.length.toLocaleString()}` : s.text && !s.running ? "No results" : ""}
          </span>
          <div className="flex justify-end gap-1">
            <IconButton icon={Replace} label="Replace" keys={replaceKey} pressed={replacing} onClick={() => set({ replacing: !replacing })} />
            <IconButton icon={ChevronUp} label="Previous Result" keys={previous} disabled={!s.hits.length} onClick={() => stepHit(-1)} />
            <IconButton icon={ChevronDown} label="Next Result" keys={next} disabled={!s.hits.length} onClick={() => stepHit(1)} />
          </div>
        </div>
        {replacing && (
          <>
            <InputGroup>
              <InputGroupAddon><Replace /></InputGroupAddon>
              <InputGroupInput id="replace" aria-label="Replace With" placeholder="Replace With" value={words} onChange={(e) => setWords(e.target.value)} onKeyDown={(e) => {
                if (e.key === "Enter") void replace(e.ctrlKey)
                if (e.key === "Escape") set({ replacing: false })
              }} />
            </InputGroup>
            <div className="grid w-[round(down,100%,calc(2*var(--dot)))] grid-cols-2 gap-2">
              <Button variant="outline" disabled={busy || s.current < 0} onClick={() => void replace(false)}>Replace</Button>
              <Button variant="outline" disabled={busy || s.running || !s.hits.length} onClick={() => void replace(true)}>Replace All</Button>
            </div>
          </>
        )}
        {s.running && tab.doc.page_count > 25 && <Progress value={(s.done / tab.doc.page_count) * 100} />}
      </div>
      <ScrollArea className="flex-1" onScroll={(e) => {
        const el = e.currentTarget
        if (el.scrollTop + el.clientHeight > el.scrollHeight - 400 && limit < s.hits.length) setLimit((l) => l + PAGE)
      }}><div className="p-1">
        {s.hits.slice(0, limit).map((h, i) => {
          const header = h.page !== page
          page = h.page
          return (
            <div key={i}>
              {header && <h3 className="text-muted-foreground px-3 pt-3 pb-2 text-xs font-medium">Page {h.page + 1}</h3>}
              <Item asChild size="xs" className={cn("hover:bg-muted border-0", i === s.current && "bg-background ring-border ring-1")}>
              <button onClick={() => show(i)} aria-current={i === s.current}>
                <span className="min-w-0 text-left leading-snug break-words">
                <span className="text-muted-foreground">{h.before}</span>
                <mark className="bg-yellow-200 text-black">{h.text}</mark>
                <span className="text-muted-foreground">{h.after}</span>
                </span>
              </button>
              </Item>
            </div>
          )
        })}
        {!s.text && <EmptyNote>Type a word or phrase. Results from every page appear here.</EmptyNote>}
        {s.text && !s.running && !s.hits.length && <EmptyNote>Nothing found for “{s.text}”. Scanned pages need text recognition first (Document menu).</EmptyNote>}
        {s.hits.length > 0 && !s.running && s.hits.length > limit && <p className="text-muted-foreground p-3 text-center text-xs">{plural(s.hits.length - limit, "more result")}</p>}
      </div></ScrollArea>
    </>
  )
}
