import {
  ArrowDownToLine, BookOpen, Camera, ChevronDown, ChevronLeft, ChevronRight, FolderOpen, Glasses, Hand, Maximize, MousePointer2, Printer, Redo2, RectangleVertical,
  RotateCw, Save, Search, StretchHorizontal, Undo2, ZoomIn, ZoomOut,
} from "lucide-react"
import { useEffect, useState } from "react"
import { ActionButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Separator } from "@/components/ui/separator"
import { byId, runAction } from "@/lib/actions"
import { findPage, pageLabel } from "@/lib/pages"
import { useStore, type Tab } from "@/lib/store"
import { goTo, viewer, zoomTo } from "@/viewer/api"

const Divider = () => <Separator orientation="vertical" className="mx-1 h-4! self-center!" />

/** Three equal-weight columns, so page and zoom controls stay on the window's centre line. */
export function Toolbar({ tab }: { tab: Tab }) {
  const tool = useStore((s) => s.tool)
  const typing = useStore((s) => s.typing)
  return (
    <div className="bg-background grid h-[var(--tools)] shrink-0 grid-cols-[1fr_auto_1fr] items-center border-b px-2" data-bar="tools" role="toolbar" aria-label="Main">
      <div className="flex items-center gap-0.5">
        <ActionButton id="file.open" icon={FolderOpen} />
        <ActionButton id="file.save" icon={Save} disabled={!tab.doc.dirty && !!tab.doc.path && !typing} />
        <ActionButton id="file.print" icon={Printer} />
        <ActionButton id="file.export" icon={ArrowDownToLine} />
        <Divider />
        <ActionButton id="edit.undo" icon={Undo2} />
        <ActionButton id="edit.redo" icon={Redo2} />
        <Divider />
        <ActionButton id="tool.select" icon={MousePointer2} pressed={tool === "select"} />
        <ActionButton id="tool.hand" icon={Hand} pressed={tool === "hand"} />
      </div>
      <div className="flex items-center gap-0.5" data-center>
        <ActionButton id="go.prev" icon={ChevronLeft} disabled={tab.view.page === 0} />
        <PageBox tab={tab} />
        <ActionButton id="go.next" icon={ChevronRight} disabled={tab.view.page >= tab.doc.page_count - 1} />
        <Divider />
        <ActionButton id="view.zoom_out" icon={ZoomOut} />
        <ZoomBox tab={tab} />
        <ActionButton id="view.zoom_in" icon={ZoomIn} />
      </div>
      <div className="flex items-center justify-end gap-0.5">
        <ActionButton id="view.fit_page" icon={RectangleVertical} pressed={tab.view.fit === "page"} />
        <ActionButton id="view.fit_width" icon={StretchHorizontal} pressed={tab.view.fit === "width"} />
        <Divider />
        <LayoutMenu />
        <ActionButton id="view.rotate_cw" icon={RotateCw} />
        <Divider />
        <ActionButton id="tool.snapshot" icon={Camera} pressed={tool === "snapshot"} />
        <ActionButton id="edit.find" icon={Search} />
        <ActionButton id="view.read" icon={Glasses} />
        <ActionButton id="view.fullscreen" icon={Maximize} />
      </div>
    </div>
  )
}

function PageBox({ tab }: { tab: Tab }) {
  const [draft, setDraft] = useState<string | null>(null)
  const page = pageLabel(tab, tab.view.page)
  return (
    <div className="flex items-center gap-1.5 text-xs/relaxed tabular-nums">
      <Input
        aria-label="Page"
        className="w-12 text-center tabular-nums"
        value={draft ?? page}
        onFocus={(e) => e.target.select()}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => setDraft(null)}
        onKeyDown={(e) => {
          if (e.key !== "Enter") return
          const n = draft == null ? null : findPage(tab, draft)
          if (n != null) goTo(n)
          setDraft(null)
          viewer()?.focus()
        }}
      />
      <span className="text-muted-foreground min-w-12">{tab.labels ? `(${tab.view.page + 1} of ${tab.doc.page_count})` : `of ${tab.doc.page_count}`}</span>
    </div>
  )
}

/** After a view choice the arrow keys should scroll, not reopen the menu. */
const toPage = (e: Event) => {
  e.preventDefault()
  viewer()?.focus()
}

function ZoomBox({ tab }: { tab: Tab }) {
  const [zoom, setZoom] = useState(1)
  const right = useStore((s) => s.prefs.right)
  // The real zoom in fit modes is only known after layout.
  useEffect(() => {
    const id = requestAnimationFrame(() => setZoom(viewer()?.zoom() ?? 1))
    return () => cancelAnimationFrame(id)
  }, [tab.view, tab.geometry, right])
  useEffect(() => {
    const update = () => requestAnimationFrame(() => setZoom(viewer()?.zoom() ?? 1))
    addEventListener("resize", update)
    return () => removeEventListener("resize", update)
  }, [])
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" aria-label="Zoom" className="w-16 justify-between tabular-nums">
          {Math.round(zoom * 100)}%<ChevronDown className="opacity-50" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="center" className="w-40" onCloseAutoFocus={toPage}>
        {["view.fit_page", "view.fit_width"].map((id) => (
          <DropdownMenuCheckboxItem key={id} checked={byId[id].checked!()} onCheckedChange={() => runAction(id)}>{byId[id].label}</DropdownMenuCheckboxItem>
        ))}
        <DropdownMenuSeparator />
        {[0.1, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4, 8, 16].map((z) => <DropdownMenuItem key={z} onSelect={() => zoomTo(z)}>{z * 100}%</DropdownMenuItem>)}
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => runAction("view.zoom_to")}>Other…</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function LayoutMenu() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Page layout" title="Page layout"><BookOpen /></Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="center" className="w-60" onCloseAutoFocus={toPage}>
        {["view.single", "view.continuous", "view.double", "view.double_continuous"].map((id) => (
          <DropdownMenuCheckboxItem key={id} checked={byId[id].checked!()} onCheckedChange={() => runAction(id)}>{byId[id].label}</DropdownMenuCheckboxItem>
        ))}
        <DropdownMenuSeparator />
        {["view.split", "view.cover", "view.annots", "view.read"].map((id) => (
          <DropdownMenuCheckboxItem key={id} checked={byId[id].checked!()} onCheckedChange={() => runAction(id)}>{byId[id].label}</DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
