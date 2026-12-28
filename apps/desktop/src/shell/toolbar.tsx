import {
  ArrowUpFromLine, BookOpen, Camera, ChevronLeft, ChevronRight, Columns2, FolderOpen, Glasses, Hand, Maximize, Minus, MousePointer2, Plus, Printer, Redo2, RectangleVertical,
  RotateCw, Save, Search, StretchHorizontal, Undo2, createLucideIcon,
} from "lucide-react"
import { useState } from "react"
import { cn } from "@/lib/utils"
import { ActionButton, Tip } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Separator } from "@/components/ui/separator"
import { byId, runAction } from "@/lib/actions"
import { findPage, pageLabel } from "@/lib/pages"
import { useStore, type Tab } from "@/lib/store"
import { goTo, useZoom, viewer, zoomTo } from "@/viewer/api"

const Divider = () => <Separator orientation="vertical" className="mx-1 h-5! self-center! max-[1063px]:hidden" />
/** "1:1", drawn like the other icons. */
const ActualSize = createLucideIcon("actual-size", [
  ["path", { d: "m4 9 3-3v12", key: "a" }], ["path", { d: "m16 9 3-3v12", key: "b" }], ["path", { d: "M12 9.5h.01", key: "c" }], ["path", { d: "M12 15.5h.01", key: "d" }],
])

/**
 * Groups left and right mirror each other. In the middle two steppers of the same size, page and zoom,
 * meet on the window's centre line, with three pointer tools on one side and three sizes on the other.
 */
export function Toolbar({ tab }: { tab: Tab }) {
  const tool = useStore((s) => s.tool)
  const typing = useStore((s) => s.typing)
  const split = useStore((s) => !!s.split)
  return (
    <div className="bg-background centre-line h-[var(--bar)] shrink-0 border-b px-1 min-[1064px]:px-2 [--mid:552px] min-[1064px]:[--mid:584px]" data-bar="tools" role="toolbar" aria-label="Main">
      <div className="flex items-center gap-1">
        <ActionButton id="file.open" icon={FolderOpen} />
        <ActionButton id="file.save" icon={Save} disabled={!tab.doc.dirty && !!tab.doc.path && !typing} />
        <ActionButton id="file.print" icon={Printer} />
        <ActionButton id="file.export" icon={ArrowUpFromLine} />
        <Divider />
        <ActionButton id="edit.undo" icon={Undo2} />
        <ActionButton id="edit.redo" icon={Redo2} />
      </div>
      <div className="flex gap-4" data-center data-mirror>
        <div className="flex gap-1">
          <ActionButton id="tool.select" icon={MousePointer2} pressed={tool === "select"} />
          <ActionButton id="tool.hand" icon={Hand} pressed={tool === "hand"} />
          <ActionButton id="tool.snapshot" icon={Camera} pressed={tool === "snapshot"} />
        </div>
        <div className="flex gap-1">
          <ActionButton id="go.prev" icon={ChevronLeft} disabled={tab.view.page === 0} />
          <PageBox tab={tab} />
          <ActionButton id="go.next" icon={ChevronRight} disabled={tab.view.page >= tab.doc.page_count - 1} />
        </div>
        <div className="flex gap-1">
          <ActionButton id="view.zoom_out" icon={Minus} />
          <ZoomBox />
          <ActionButton id="view.zoom_in" icon={Plus} />
        </div>
        <Sizes tab={tab} />
      </div>
      <div className="flex items-center justify-end gap-1">
        <LayoutMenu />
        <ActionButton id="view.rotate_cw" icon={RotateCw} />
        <Divider />
        <ActionButton id="view.split" icon={Columns2} pressed={split} />
        <ActionButton id="edit.find" icon={Search} />
        <ActionButton id="view.read" icon={Glasses} />
        <ActionButton id="view.fullscreen" icon={Maximize} />
      </div>
    </div>
  )
}

function Sizes({ tab }: { tab: Tab }) {
  const zoom = useZoom()
  const { fit } = tab.view
  return (
    <div className="flex gap-1">
      <ActionButton id="view.actual" icon={ActualSize} pressed={fit === "none" && Math.abs(zoom - 1) < 0.001} />
      <ActionButton id="view.fit_page" icon={RectangleVertical} pressed={fit === "page"} />
      <ActionButton id="view.fit_width" icon={StretchHorizontal} pressed={fit === "width"} />
    </div>
  )
}

/** Both boxes in the middle: the same size, with their text in the middle too. */
const readout = "border-input bg-clip-padding bg-input/20 dark:bg-input/30 h-7 w-24 min-[1064px]:w-28 px-1 text-center font-normal"

/** Shows "3 / 12"; while typing it holds just the page to go to. */
function PageBox({ tab }: { tab: Tab }) {
  const [draft, setDraft] = useState<string | null>(null)
  const label = pageLabel(tab, tab.view.page)
  const [n, count] = [(tab.view.page + 1).toLocaleString(), tab.doc.page_count.toLocaleString()]
  const shown = tab.labels ? `${label} (${n} / ${count})` : `${n} / ${count}`
  return (
    <Tip label={`Page ${n} of ${count}`}>
      <span className="relative flex">
      <Input
        aria-label="Page"
        className={cn(readout, draft == null && "text-transparent")}
        value={draft ?? shown}
        onFocus={(e) => {
          const el = e.target
          setDraft(label)
          requestAnimationFrame(() => el.select())
        }}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => setDraft(null)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" && e.key !== "Escape") return
          const n = draft == null || e.key === "Escape" ? null : findPage(tab, draft)
          if (n != null) goTo(n)
          setDraft(null)
          viewer()?.focus()
        }}
      />
      {/* A text box sets its text up to a pixel lower than a button does, so at rest both boxes use the same one. */}
      {draft == null && <span aria-hidden className="pointer-events-none absolute inset-0 flex items-center justify-center overflow-hidden px-1 text-xs/relaxed whitespace-nowrap"><span data-centred>{shown}</span></span>}
      </span>
    </Tip>
  )
}

/** After a view choice the arrow keys should scroll, not reopen the menu. */
const toPage = (e: Event) => {
  e.preventDefault()
  viewer()?.focus()
}

function ZoomBox() {
  const zoom = useZoom()
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="outline" aria-label="Zoom" title="Zoom" className={readout}><span data-centred>{Math.round(zoom * 100)}%</span></Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="center" className="w-40" onCloseAutoFocus={toPage}>
        {["view.actual", "view.fit_page", "view.fit_width"].map((id) => (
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
        <Button variant="ghost" size="icon" aria-label="Page Layout" title="Page Layout"><BookOpen /></Button>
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
