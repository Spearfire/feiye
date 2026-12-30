import { FileText, FolderOpen, Search, TriangleAlert } from "lucide-react"
import { useState } from "react"
import { create } from "zustand"
import { Check, EmptyNote } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group"
import { Item, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "@/components/ui/item"
import { Progress } from "@/components/ui/progress"
import { ScrollArea } from "@/components/ui/scroll-area"
import { openOne, runJob } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { show, startSearch } from "@/lib/search"
import { showPanel } from "@/lib/sides"
import { useStore } from "@/lib/store"
import type { SearchHit, SearchOptions } from "@/lib/types"
import { plural } from "@/lib/utils"
import { SearchToggles } from "@/panels/search"
import { reveal } from "@/viewer/api"
import { close, Modal } from "./modal"

interface Hits { path: string; name: string; folder: string; hits: SearchHit[]; more: boolean }
interface Found { files: Hits[]; unread: { path: string; name: string; reason: string }[]; searched: number; total: number; stopped: boolean }
type Query = { text: string } & SearchOptions

/** Kept while the app is open, so that the results are still there after one of them was opened. */
const useFolder = create<{ dir: string | null; deep: boolean; query: Query; found: Found | null; asked: Query | null }>(() => ({
  dir: null, deep: true, query: { text: "", match_case: false, whole_word: false, regex: false }, found: null, asked: null,
}))
const put = useFolder.setState
const FILES = 50
const FEW = 5

export function FolderDialog() {
  const { dir, deep, query, found, asked } = useFolder()
  const job = useStore((s) => s.jobs.find((j) => j.label === "Searching"))
  const pick = async () => {
    const next = await host.pickFolder("Choose a Folder to Search")
    if (next) put({ dir: next, found: null })
  }
  const run = async () => {
    put({ found: null, asked: query })
    const found = await runJob<Found>("Searching", "search.folder", { dir, deep, query }, false)
    if (found) put({ found })
  }
  const total = found?.files.reduce((n, f) => n + f.hits.length, 0) ?? 0
  const more = found?.files.some((f) => f.more) || found?.stopped
  const summary = !found ? "" : `${total.toLocaleString()}${more ? " or more" : ""} ${total === 1 ? "result" : "results"} in ${plural(found.files.length, "file")}. ${found.stopped ? `Stopped after ${found.searched.toLocaleString()} of ${plural(found.total, "PDF")}.` : `${plural(found.searched, "PDF")} searched.`}`
  return (
    <Modal title="Search a Folder" width={720} flush action="Search" disabled={!!job || !dir || !query.text.trim()} onAction={() => void run()}
      cancel={job ? "Stop" : "Close"} onCancel={() => (job ? void call("job.cancel", { id: job.id }) : close())}
      extra={job ? (
        <div className="flex items-center gap-3">
          <Progress className="w-40" value={job.total ? (job.done / job.total) * 100 : 0} aria-label="Progress" />
          <span className="text-muted-foreground text-xs/relaxed tabular-nums">{job.total ? `${job.done.toLocaleString()} of ${plural(job.total, "PDF")}` : "Looking for PDFs"}</span>
        </div>
      ) : <span data-testid="folder-summary" className="text-muted-foreground min-w-0 truncate text-xs/relaxed tabular-nums">{summary}</span>}>
      <div className="grid h-[min(560px,calc(100vh-13.5rem))] grid-rows-[auto_minmax(0,1fr)] border-y">
        <fieldset disabled={!!job} className="grid gap-3 border-b p-4">
          <Button type="button" variant="outline" className="min-w-0 justify-start text-xs/relaxed font-normal" title={dir ?? undefined} onClick={() => void pick()}><FolderOpen /><span className="truncate">{dir ?? "Choose a Folder"}</span></Button>
          <div className="flex gap-2">
            <InputGroup className="flex-1">
              <InputGroupAddon><Search /></InputGroupAddon>
              <InputGroupInput aria-label="Find in Folder" placeholder="Find in Every PDF" value={query.text} onChange={(e) => put({ query: { ...query, text: e.target.value } })} />
            </InputGroup>
            <SearchToggles value={query} onToggle={(k) => put({ query: { ...query, [k]: !query[k] } })} />
          </div>
          <Check label="Include the Folders Inside" checked={deep} onChange={(deep) => put({ deep })} />
        </fieldset>
        <ScrollArea><Results found={found} asked={asked} busy={!!job} /></ScrollArea>
      </div>
    </Modal>
  )
}

async function go(file: Hits, index: number, asked: Query) {
  close()
  const id = await openOne(file.path)
  if (id === undefined) return
  const hit = file.hits[index]
  showPanel("search")
  if (hit.rects[0]) reveal(hit.page, hit.rects[0])
  await startSearch(asked, id, false)
  show(index, id)
}

function Results({ found, asked, busy }: { found: Found | null; asked: Query | null; busy: boolean }) {
  const [limit, setLimit] = useState(FILES)
  const [all, setAll] = useState<string[]>([])
  if (busy) return null
  if (!found || !asked) return <EmptyNote>Choose a folder and type a word or phrase. Nothing in the folder is changed.</EmptyNote>
  if (!found.total) return <EmptyNote>There are no PDFs in this folder.</EmptyNote>
  return (
    <div className="p-1">
      {!found.files.length && <EmptyNote>Nothing found for “{asked.text}”.</EmptyNote>}
      {found.files.slice(0, limit).map((f) => (
        <section key={f.path} aria-label={f.name}>
          <h3 className="flex items-center gap-2 px-3 pt-3 pb-1 text-xs font-medium" title={f.path}>
            <FileText className="text-muted-foreground size-3.5 shrink-0" />
            <span className="truncate">{f.name}</span>
            {f.folder && <span className="text-muted-foreground min-w-0 flex-1 truncate font-normal">{f.folder}</span>}
            <span className="text-muted-foreground ml-auto shrink-0 font-normal tabular-nums">{f.hits.length.toLocaleString()}{f.more ? " or more" : ""}</span>
          </h3>
          {f.hits.slice(0, all.includes(f.path) ? undefined : FEW).map((h, i) => (
            <Item key={i} asChild size="xs" className="hover:bg-muted flex-nowrap items-start border-0">
              <button type="button" onClick={() => void go(f, i, asked)}>
                <span className="min-w-0 flex-1 text-left leading-snug break-words">
                  <span className="text-muted-foreground">{h.before}</span>
                  <mark className="bg-yellow-200 text-black">{h.text}</mark>
                  <span className="text-muted-foreground">{h.after}</span>
                </span>
                <span className="text-muted-foreground shrink-0 leading-snug tabular-nums">Page {h.page + 1}</span>
              </button>
            </Item>
          ))}
          {f.hits.length > FEW && !all.includes(f.path) && <Button type="button" variant="ghost" className="w-full" onClick={() => setAll([...all, f.path])}>Show All {f.hits.length.toLocaleString()}</Button>}
        </section>
      ))}
      {found.files.length > limit && <Button type="button" variant="ghost" className="w-full" onClick={() => setLimit(limit + FILES)}>Show More Files</Button>}
      {found.unread.length > 0 && (
        <section aria-label="Not Searched">
          <h3 className="px-3 pt-3 pb-1 text-xs font-medium">{plural(found.unread.length, "file")} could not be searched</h3>
          {found.unread.map((u) => (
            <Item key={u.path} size="xs" className="border-0" title={u.path}>
              <ItemMedia variant="icon"><TriangleAlert /></ItemMedia>
              <ItemContent className="min-w-0"><ItemTitle className="block w-full truncate">{u.name}</ItemTitle><ItemDescription className="line-clamp-none">{u.reason}</ItemDescription></ItemContent>
            </Item>
          ))}
        </section>
      )}
    </div>
  )
}
