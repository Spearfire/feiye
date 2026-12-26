import { BookmarkPlus, ChevronRight, MoreHorizontal } from "lucide-react"
import { useEffect, useState } from "react"
import { EmptyNote, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { attempt, change } from "@/lib/docs"
import { call } from "@/lib/host"
import type { Tab } from "@/lib/store"
import type { OutlineItem } from "@/lib/types"
import { cn } from "@/lib/utils"
import { goTo, selectedText } from "@/viewer/api"
import { followTarget } from "@/viewer/link-layer"

type Path = number[]
/** Returns a copy of the tree with the list containing `path` replaced. */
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
    const title = (await selectedText()).replace(/\s+/g, " ").trim().slice(0, 120) || `Page ${tab.view.page + 1}`
    store([...(items ?? []), { title, page: tab.view.page, children: [] }])
    setRenaming(String(items?.length ?? 0))
  }
  // The deepest entry at or before the current page.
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
      <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {items && !items.length && <EmptyNote>No bookmarks yet. Add one for the page you are on.</EmptyNote>}
        <ul>{items?.map((it, i) => <Node key={`${i}${it.title}`} it={it} path={[i]} {...shared} />)}</ul>
      </div>
      <PanelFooter><Button variant="outline" className="w-full" onClick={() => void add()}><BookmarkPlus />Add bookmark</Button></PanelFooter>
    </>
  )
}
export const PanelFooter = ({ children }: { children: React.ReactNode }) => <footer className="flex shrink-0 gap-2 border-t p-3">{children}</footer>

interface Shared {
  items: OutlineItem[]
  current: string
  renaming: string | null
  setRenaming: (k: string | null) => void
  store: (next: OutlineItem[]) => void
  page: number
}
function Node({ it, path, ...shared }: { it: OutlineItem; path: Path } & Shared) {
  const { items, current, renaming, setRenaming, store, page } = shared
  const key = path.join(".")
  const [open, setOpen] = useState(it.open ?? path.length < 2)
  return (
    <li>
      <div className={cn("group hover:bg-muted flex h-7 items-center rounded-md pr-1", key === current && "bg-muted")} style={{ paddingLeft: (path.length - 1) * 14 }}>
        <Button variant="ghost" size="icon-sm" aria-label={open ? "Collapse" : "Expand"} className={cn(!it.children.length && "invisible")} onClick={() => setOpen(!open)}>
          <ChevronRight className={cn("transition-transform", open && "rotate-90")} />
        </Button>
        {renaming === key ? (
          <TextInput autoFocus defaultValue={it.title} aria-label="Bookmark name" className="h-6 flex-1 px-1.5" onFocus={(e) => e.target.select()}
            onBlur={(e) => {
              setRenaming(null)
              const title = e.target.value.trim()
              if (title && title !== it.title) store(edit(items, path, (l, i) => ((l[i] = { ...l[i], title }), l)))
            }}
            onKeyDown={(e) => (e.key === "Enter" || e.key === "Escape") && e.currentTarget.blur()} />
        ) : (
          <Button variant="ghost" className="min-w-0 flex-1 justify-start bg-transparent! px-1" title={it.title} style={{ fontWeight: it.bold ? 600 : 400, fontStyle: it.italic ? "italic" : undefined }}
            onClick={() => (it.page != null ? goTo(it.page, it.y) : it.url && void followTarget({ url: it.url }))}>
            <span className="truncate">{it.title}</span>
          </Button>
        )}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-xs" aria-label="Bookmark actions" className="opacity-0 group-hover:opacity-100 data-[state=open]:opacity-100"><MoreHorizontal /></Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" onCloseAutoFocus={(e) => e.preventDefault()}>
            <DropdownMenuItem onSelect={() => setTimeout(() => setRenaming(key))}>Rename</DropdownMenuItem>
            <DropdownMenuItem onSelect={() => store(edit(items, path, (l, i) => ((l[i] = { ...l[i], page: page, y: null }), l)))}>Point to this page</DropdownMenuItem>
            <DropdownMenuItem disabled={!path[path.length - 1]} onSelect={() => store(edit(items, path, (l, i) => {
              const [me] = l.splice(i, 1)
              l[i - 1] = { ...l[i - 1], open: true, children: [...l[i - 1].children, me] }
              return l
            }))}>Move under previous</DropdownMenuItem>
            <DropdownMenuItem disabled={!path[path.length - 1]} onSelect={() => store(edit(items, path, (l, i) => (([l[i - 1], l[i]] = [l[i], l[i - 1]]), l)))}>Move up</DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onSelect={() => store(edit(items, path, (l, i) => (l.splice(i, 1), l)))}>Delete</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {open && it.children.length > 0 && <ul>{it.children.map((c, i) => <Node key={`${i}${c.title}`} it={c} path={[...path, i]} {...shared} />)}</ul>}
    </li>
  )
}
