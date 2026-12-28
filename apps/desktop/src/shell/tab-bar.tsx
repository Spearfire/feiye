import { FileText, House, Plus, X } from "lucide-react"
import { memo, useEffect, useRef } from "react"
import { useShallow } from "zustand/react/shallow"
import { Tip } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuTrigger } from "@/components/ui/context-menu"
import { attempt, closeTabs, openFiles, save } from "@/lib/docs"
import { call } from "@/lib/host"
import { set, splitWith, useStore } from "@/lib/store"
import { cn } from "@/lib/utils"
import { endEditing, viewer } from "@/viewer/api"

/** shadcn's line tabs, as tall as their bar, with the line along the top edge. */
const tab = "h-full max-w-60 flex-none rounded-none border-0 border-r border-border! w-words pr-4 pl-[15px] after:inset-x-0! after:top-0! after:bottom-auto! data-active:bg-background!"

/** After a click the keyboard belongs to the document. With the keyboard, focus stays to go on to the next tab. */
const read = (e: React.MouseEvent) => e.detail > 0 && requestAnimationFrame(() => viewer()?.focus())

export const TabBar = memo(function TabBar() {
  const docs = useStore(useShallow((s) => s.tabs.map((t) => t.doc)))
  const active = useStore((s) => s.active)
  const list = useRef<HTMLDivElement>(null)
  useEffect(() => void list.current?.querySelector("[data-state=active]")?.scrollIntoView({ block: "nearest", inline: "nearest" }), [active])
  return (
    <Tabs value={active == null ? "home" : String(active)} onValueChange={(v) => (endEditing(), set({ active: v === "home" ? null : +v }))}
      className="bg-sidebar h-[var(--bar)] shrink-0 flex-row! items-stretch gap-0 border-b" data-bar="tabs">
      <TabsList ref={list} onWheel={(e) => !e.deltaX && e.currentTarget.scrollBy({ left: e.deltaY })} variant="line" aria-label="Open Documents" className="h-full! min-w-0 justify-start gap-0 overflow-x-auto overflow-y-hidden p-0 [scrollbar-width:none]">
        <TabsTrigger value="home" className={tab}><House />Home</TabsTrigger>
        {docs.map((t) => (
          <ContextMenu key={t.id}>
          <ContextMenuTrigger asChild>
          <div className="group relative flex h-full shrink-0" onAuxClick={(e) => e.button === 1 && void closeTabs([t.id])}>
            <TabsTrigger value={String(t.id)} title={t.path ?? t.name} onClick={read} className={cn(tab, "min-w-32 justify-start pr-10")}>
              <FileText /><span className="truncate">{t.name}</span>
            </TabsTrigger>
            <Button variant="ghost" size="icon-xs" aria-label={`Close ${t.name}`} className="absolute top-1/2 inset-y-2 top-2! right-3 translate-y-0!" onClick={() => void closeTabs([t.id])}>
              {t.dirty && <span className="bg-foreground absolute size-2 rounded-full group-hover:opacity-0" title="Unsaved Changes" />}
              <X className={cn("size-3!", t.id !== active || t.dirty ? "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" : "opacity-60")} />
            </Button>
          </div>
          </ContextMenuTrigger>
          <ContextMenuContent className="min-w-48">
            <ContextMenuItem onSelect={() => void save(t.id)} disabled={!t.dirty && !!t.path}>Save</ContextMenuItem>
            <ContextMenuItem onSelect={() => (active == null && set({ active: t.id }), splitWith(t.id))}>Open in Split View</ContextMenuItem>
            <ContextMenuItem disabled={!t.path} onSelect={() => void attempt(() => call("platform.reveal", { path: t.path }))}>Show in Folder</ContextMenuItem>
            <ContextMenuItem disabled={!t.path} onSelect={() => void navigator.clipboard.writeText(t.path!)}>Copy Path</ContextMenuItem>
            <ContextMenuSeparator />
            <ContextMenuItem onSelect={() => void closeTabs([t.id])}>Close</ContextMenuItem>
            <ContextMenuItem disabled={docs.length < 2} onSelect={() => void closeTabs(docs.filter((o) => o.id !== t.id).map((o) => o.id))}>Close Others</ContextMenuItem>
            <ContextMenuItem disabled={t === docs[docs.length - 1]} onSelect={() => void closeTabs(docs.slice(docs.indexOf(t) + 1).map((o) => o.id))}>Close Tabs to the Right</ContextMenuItem>
          </ContextMenuContent>
          </ContextMenu>
        ))}
      </TabsList>
      <div className="flex items-center px-1">
        <Tip label="Open" keys="Ctrl+O"><Button variant="ghost" size="icon" aria-label="Open" onClick={() => void openFiles()}><Plus /></Button></Tip>
      </div>
    </Tabs>
  )
})
