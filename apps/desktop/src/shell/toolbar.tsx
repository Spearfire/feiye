import {
  ArrowDownToLine, BookOpen, ChevronDown, ChevronLeft, ChevronRight, FolderOpen, Hand, Maximize, Minus, MousePointer2, Plus, Printer, Redo2, RotateCw,
  Save, Settings2, Undo2,
} from "lucide-react"
import { useEffect, useState } from "react"
import { ActionButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Separator } from "@/components/ui/separator"
import { byId, runAction } from "@/lib/actions"
import { useStore, type Tab } from "@/lib/store"
import { goTo, viewer, zoomTo } from "@/viewer/api"

const Divider = () => <Separator orientation="vertical" className="mx-1 data-[orientation=vertical]:h-5" />

/** Three equal-weight columns, so page and zoom controls stay on the window's centre line. */
export function Toolbar({ tab }: { tab: Tab }) {
  const tool = useStore((s) => s.tool)
  return (
    <div className="grid h-[var(--bar)] shrink-0 grid-cols-[1fr_auto_1fr] items-center border-b px-2" data-bar="tools" role="toolbar" aria-label="Main">
      <div className="flex items-center gap-0.5">
        <ActionButton id="file.open" icon={FolderOpen} />
        <ActionButton id="file.save" icon={Save} disabled={!tab.doc.dirty && !!tab.doc.path} />
        <ActionButton id="file.print" icon={Printer} />
        <ActionButton id="file.export" icon={ArrowDownToLine} />
        <Divider />
        <ActionButton id="edit.undo" icon={Undo2} />
        <ActionButton id="edit.redo" icon={Redo2} />
      </div>
      <div className="flex items-center gap-0.5" data-center>
        <ActionButton id="go.prev" icon={ChevronLeft} disabled={tab.view.page === 0} />
        <PageBox tab={tab} />
        <ActionButton id="go.next" icon={ChevronRight} disabled={tab.view.page >= tab.doc.page_count - 1} />
        <Divider />
        <ActionButton id="view.zoom_out" icon={Minus} />
        <ZoomBox tab={tab} />
        <ActionButton id="view.zoom_in" icon={Plus} />
      </div>
      <div className="flex items-center justify-end gap-0.5">
        <ActionButton id="tool.select" icon={MousePointer2} pressed={tool === "select"} />
        <ActionButton id="tool.hand" icon={Hand} pressed={tool === "hand"} />
        <Divider />
        <LayoutMenu />
        <ActionButton id="view.rotate_cw" icon={RotateCw} />
        <ActionButton id="view.fullscreen" icon={Maximize} />
        <ActionButton id="edit.settings" icon={Settings2} />
      </div>
    </div>
  )
}

function PageBox({ tab }: { tab: Tab }) {
  const [draft, setDraft] = useState<string | null>(null)
  const page = tab.view.page + 1
  return (
    <div className="flex items-center gap-1.5 text-[13px] tabular-nums">
      <Input
        aria-label="Page"
        className="h-7 w-14 text-center text-[13px] md:text-[13px]"
        value={draft ?? page}
        onFocus={(e) => e.target.select()}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => setDraft(null)}
        onKeyDown={(e) => {
          if (e.key !== "Enter") return
          const n = parseInt(draft ?? "", 10)
          if (n) goTo(n - 1)
          setDraft(null)
          viewer()?.focus()
        }}
      />
      <span className="text-muted-foreground w-14">of {tab.doc.page_count}</span>
    </div>
  )
}

function ZoomBox({ tab }: { tab: Tab }) {
  const [zoom, setZoom] = useState(1)
  // The real zoom in fit modes is only known after layout.
  useEffect(() => {
    const id = requestAnimationFrame(() => setZoom(viewer()?.zoom() ?? 1))
    return () => cancelAnimationFrame(id)
  }, [tab.view, tab.geometry, tab.organize])
  useEffect(() => {
    const update = () => requestAnimationFrame(() => setZoom(viewer()?.zoom() ?? 1))
    addEventListener("resize", update)
    return () => removeEventListener("resize", update)
  }, [])
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="sm" aria-label="Zoom" className="w-[5.25rem] justify-between px-2 text-[13px] font-normal tabular-nums">
          {Math.round(zoom * 100)}%<ChevronDown className="opacity-50" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="center" className="w-40">
        {["view.fit_width", "view.fit_page"].map((id) => (
          <DropdownMenuCheckboxItem key={id} checked={byId[id].checked!()} onCheckedChange={() => runAction(id)}>{byId[id].label}</DropdownMenuCheckboxItem>
        ))}
        <DropdownMenuSeparator />
        {[0.5, 0.75, 1, 1.25, 1.5, 2, 4, 8].map((z) => <DropdownMenuItem key={z} inset onSelect={() => zoomTo(z)}>{z * 100}%</DropdownMenuItem>)}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function LayoutMenu() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon-sm" aria-label="Page layout" title="Page layout"><BookOpen /></Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="center" className="w-60">
        {["view.single", "view.continuous", "view.double", "view.double_continuous"].map((id) => (
          <DropdownMenuCheckboxItem key={id} checked={byId[id].checked!()} onCheckedChange={() => runAction(id)}>{byId[id].label}</DropdownMenuCheckboxItem>
        ))}
        <DropdownMenuSeparator />
        {["view.cover", "view.annots", "view.read"].map((id) => (
          <DropdownMenuCheckboxItem key={id} checked={byId[id].checked!()} onCheckedChange={() => runAction(id)}>{byId[id].label}</DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
