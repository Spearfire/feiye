import { ScrollArea } from "@/components/ui/scroll-area"
import { byId } from "@/lib/actions"
import { actionOf, isOpen, togglePanel } from "@/lib/sides"
import { useStore, type Panel, type Side, type Tab, type ToolPanel, type ViewPanel } from "@/lib/store"
import { cn } from "@/lib/utils"
import { CommentsPanel } from "./comments"
import { ComparePanel } from "./compare"
import { AttachmentsPanel, LayersPanel, SignaturesPanel } from "./document-parts"
import { EditTools, ExportTools, FormTools, PagesTools, ProtectTools, RedactTools } from "./document-tools"
import { History } from "./history"
import { CommentTools, MeasureTools, SignTools } from "./markup-tools"
import { OutlinePanel } from "./outline"
import { PagesPanel } from "./pages"
import { PanelHeader } from "./panel"
import { SearchPanel } from "./search"

type Body = (p: { tab: Tab }) => React.ReactNode
/** These scroll by themselves. */
const VIEWS: Record<ViewPanel, Body> = {
  thumbnails: PagesPanel, outline: OutlinePanel, search: SearchPanel, comments: CommentsPanel,
  attachments: AttachmentsPanel, layers: LayersPanel, signatures: SignaturesPanel,
}
const TOOLS: Record<ToolPanel, Body> = {
  comment: CommentTools, sign: SignTools, measure: MeasureTools, edit: EditTools, pages: PagesTools, form: FormTools, redact: RedactTools,
  protect: ProtectTools, export: ExportTools, compare: ComparePanel,
}
export function SidePanel({ tab, panel, side }: { tab: Tab; panel: Panel; side: Side }) {
  const View = VIEWS[panel as ViewPanel]
  const Tools = TOOLS[panel as ToolPanel]
  const history = useStore(({ prefs }) => prefs.history && prefs.history_side === side && !isOpen("compare", prefs))
  const { label } = byId[actionOf(panel)]
  return (
    <aside data-panel={side} aria-label={label} className={cn("bg-sidebar flex w-[var(--panel)] shrink-0 flex-col", side === "left" ? "border-r" : "border-l")}>
      <PanelHeader title={label} onClose={() => togglePanel(panel)} />
      {View ? <View key={tab.id} tab={tab} /> : <ScrollArea className="min-h-0 flex-1"><Tools tab={tab} /></ScrollArea>}
      {history && <History tab={tab} />}
    </aside>
  )
}
