import { FileText, House, Plus, X } from "lucide-react"
import { useEffect, useRef } from "react"
import { Tip } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { closeTabs, openFiles } from "@/lib/docs"
import { set, useStore } from "@/lib/store"
import { cn } from "@/lib/utils"

/** shadcn's line tabs, as tall as their bar, with the line along the top edge. */
const tab = "h-full max-w-60 flex-none rounded-none border-0 border-r border-border! px-3 after:inset-x-0! after:top-0! after:bottom-auto! data-active:bg-background!"

export function TabBar() {
  const tabs = useStore((s) => s.tabs)
  const active = useStore((s) => s.active)
  const list = useRef<HTMLDivElement>(null)
  useEffect(() => void list.current?.querySelector("[data-state=active]")?.scrollIntoView({ block: "nearest", inline: "nearest" }), [active])
  return (
    <Tabs value={active == null ? "home" : String(active)} onValueChange={(v) => set({ active: v === "home" ? null : +v, editing: null })}
      className="bg-sidebar h-[var(--tabs)] shrink-0 flex-row! items-stretch gap-0 border-b" data-bar="tabs">
      <TabsList ref={list} variant="line" aria-label="Open documents" className="h-full! min-w-0 justify-start gap-0 overflow-x-auto overflow-y-hidden p-0 [scrollbar-width:none]">
        <TabsTrigger value="home" className={tab}><House />Home</TabsTrigger>
        {tabs.map((t) => (
          <div key={t.id} className="group relative flex h-full shrink-0" onAuxClick={(e) => e.button === 1 && void closeTabs([t.id])}>
            <TabsTrigger value={String(t.id)} title={t.doc.path ?? t.doc.name} className={cn(tab, "min-w-32 justify-start pr-8")}>
              <FileText /><span className="truncate">{t.doc.name}</span>
            </TabsTrigger>
            <Button variant="ghost" size="icon-xs" aria-label={`Close ${t.doc.name}`} className="absolute top-1/2 right-1.5 -translate-y-1/2!" onClick={() => void closeTabs([t.id])}>
              {t.doc.dirty && <span className="bg-foreground absolute size-1.5 rounded-full group-hover:opacity-0" title="Unsaved changes" />}
              <X className={cn("size-3!", t.id !== active || t.doc.dirty ? "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" : "opacity-60")} />
            </Button>
          </div>
        ))}
      </TabsList>
      <div className="flex items-center px-1">
        <Tip label="Open" keys="Ctrl+O"><Button variant="secondary" size="icon-sm" aria-label="Open" onClick={() => void openFiles()}><Plus /></Button></Tip>
      </div>
    </Tabs>
  )
}
