import { ScrollArea } from "@/components/ui/scroll-area"
import { BookmarkPlus, ChevronRight, Heading, ListOrdered, MoreHorizontal } from "lucide-react"
import { useEffect, useState } from "react"
import { EmptyNote, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from "@/components/ui/context-menu"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { runAction } from "@/lib/actions"
import { attempt, change } from "@/lib/docs"
import { call } from "@/lib/host"
import { bookmarkTitle } from "@/lib/pages"
import type { Tab } from "@/lib/store"
import type { OutlineItem } from "@/lib/types"
import { cn } from "@/lib/utils"
import { goTo } from "@/viewer/api"
import { followTarget } from "@/viewer/link-layer"
import { PanelFooter } from "./panel"

type Path = number[]
function edit(items: OutlineItem[], path: Path, f: (list: OutlineItem[], i: number) => OutlineItem[]): OutlineItem[] {
  if (path.length === 1) return f([...items], path[0])
  return items.map((it, i) => (i === path[0] ? { ...it, children: edit(it.children, path.slice(1), f) } : it))
}

export function OutlinePanel({ tab }: { tab: Tab }) {
  const [items, setItems] = useState<OutlineItem[] | null>(null)
  const [renaming, setRenaming] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    void attempt(() => call<OutlineItem[]>("outline.get", { doc: tab.id })).then((r) => live && setItems(r ?? []))
    return () => {
      live = false
    }
  }, [tab.id, tab.doc.revision])
  const store = (next: OutlineItem[]) => {
    setItems(next)
    void change("outline.set", { items: next })
  }
  const add = async () => {
    const title = await bookmarkTitle(tab, tab.view.page)
    store([...(items ?? []), { title, page: tab.view.page, children: [] }])
    setRenaming(String(items?.length ?? 0))
  }
  let current = ""
  const scan = (list: OutlineItem[], prefix: string) =>
    list.forEach((it, i) => {
      if (it.page != null && it.page <= tab.view.page) current = `${prefix}${i}`
      scan(it.children, `${prefix}${i}.`)
    })
  scan(items ?? [], "")

  const shared = { items: items ?? [], current, renaming, setRenaming, store, page: tab.view.page }
  return (
    <>
      <ScrollArea className="flex-1"><div className="p-2">
        {items && !items.length && <EmptyNote>No bookmarks yet. Add one for the page you are on, or make them from the headings.</EmptyNote>}
        <ul>{items?.map((it, i) => <Node key={`${i}${it.title}`} it={it} siblings={items.length} path={[i]} {...shared} />)}</ul>
      </div></ScrollArea>
      <PanelFooter>
        <Button variant="outline" className="flex-1" onClick={() => void add()}><BookmarkPlus />Add Bookmark</Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild><Button variant="outline" size="icon" aria-label="More Ways to Add"><MoreHorizontal /></Button></DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-52">
            <DropdownMenuItem onSelect={() => runAction("doc.headings")}><Heading />Make from Headings</DropdownMenuItem>
            <DropdownMenuItem onSelect={() => runAction("doc.contents")}><ListOrdered />Add a Contents Page</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </PanelFooter>
    </>
  )
}

interface Shared {
  items: OutlineItem[]
  current: string
  renaming: string | null
  setRenaming: (k: string | null) => void
  store: (next: OutlineItem[]) => void
  page: number
}
function Node({ it, path, siblings, ...shared }: { it: OutlineItem; path: Path; siblings: number } & Shared) {
  const { items, current, renaming, setRenaming, store, page } = shared
  const key = path.join(".")
  const [open, setOpen] = useState(it.open ?? path.length < 2)
  const i = path[path.length - 1]
  const last = i === siblings - 1
  const here = (f: (list: OutlineItem[], i: number) => OutlineItem[]) => () => store(edit(items, path, f))
  const commands: [string, () => void, boolean?][] = [
    ["Rename", () => setTimeout(() => setRenaming(key))],
    ["Point to This Page", here((l, i) => ((l[i] = { ...l[i], page, y: null }), l))],
    [it.bold ? "Normal Text" : "Bold Text", here((l, i) => ((l[i] = { ...l[i], bold: !it.bold }), l))],
    ["Move Up", here((l, i) => (([l[i - 1], l[i]] = [l[i], l[i - 1]]), l)), !i],
    ["Move Down", here((l, i) => (([l[i + 1], l[i]] = [l[i], l[i + 1]]), l)), last],
    ["Move Under Previous", here((l, i) => {
      const [me] = l.splice(i, 1)
      l[i - 1] = { ...l[i - 1], open: true, children: [...l[i - 1].children, me] }
      return l
    }), !i],
    ["Move Out", () => store(edit(items, path.slice(0, -1), (l, at) => {
      l[at] = { ...l[at], children: l[at].children.filter((_, k) => k !== i) }
      l.splice(at + 1, 0, it)
      return l
    })), path.length < 2],
    ["Delete", here((l, i) => (l.splice(i, 1), l))],
  ]
  return (
    <li>
      <ContextMenu>
      <ContextMenuTrigger asChild>
      <div className={cn("group hover:bg-muted flex h-7 items-center rounded-md", key === current && "bg-muted")} style={{ paddingLeft: (path.length - 1) * 12 }}>
        <Button variant="ghost" size="icon" aria-label={open ? "Collapse" : "Expand"} className={cn(!it.children.length && "invisible")} onClick={() => setOpen(!open)}>
          <ChevronRight className={cn("transition-transform", open && "rotate-90")} />
        </Button>
        {renaming === key ? (
          <TextInput data-interactive autoFocus defaultValue={it.title} aria-label="Bookmark Name" className="h-6 flex-1 px-2" onFocus={(e) => e.target.select()}
            onBlur={(e) => {
              setRenaming(null)
              const title = e.target.value.trim()
              if (title && title !== it.title) store(edit(items, path, (l, i) => ((l[i] = { ...l[i], title }), l)))
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") e.currentTarget.value = it.title
              if (e.key === "Escape" || e.key === "Enter") e.currentTarget.blur()
            }} />
        ) : (
          <Button variant="ghost" className="min-w-0 flex-1 justify-start bg-transparent! px-1" title={it.title} style={{ fontWeight: it.bold ? 600 : 400, fontStyle: it.italic ? "italic" : undefined }}
            onClick={() => (it.page != null ? goTo(it.page, it.y) : it.url && void followTarget({ url: it.url }))}>
            <span className="truncate">{it.title}</span>
          </Button>
        )}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon" aria-label="Bookmark Actions" className="opacity-0 group-hover:opacity-100 data-[state=open]:opacity-100"><MoreHorizontal /></Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" onCloseAutoFocus={(e) => e.preventDefault()}>
            {commands.map(([label, run, off]) => <DropdownMenuItem key={label} disabled={off} variant={label === "Delete" ? "destructive" : "default"} onSelect={run}>{label}</DropdownMenuItem>)}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      </ContextMenuTrigger>
      <ContextMenuContent>{commands.map(([label, run, off]) => <ContextMenuItem key={label} disabled={off} variant={label === "Delete" ? "destructive" : "default"} onSelect={run}>{label}</ContextMenuItem>)}</ContextMenuContent>
      </ContextMenu>
      {open && it.children.length > 0 && <ul>{it.children.map((c, i) => <Node key={`${i}${c.title}`} it={c} siblings={it.children.length} path={[...path, i]} {...shared} />)}</ul>}
    </li>
  )
}
