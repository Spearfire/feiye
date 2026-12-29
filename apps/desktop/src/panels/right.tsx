import { byId, toggleRight } from "@/lib/actions"
import { useStore, type RightPanel as Id, type Tab } from "@/lib/store"
import { ScrollArea } from "@/components/ui/scroll-area"
import { History } from "./history"
import { PanelHeader } from "./panel"
import { CommentTools, MeasureTools, SignTools } from "./markup-tools"
import { ComparePanel } from "./compare"
import { EditTools, ExportTools, FormTools, PagesTools, ProtectTools, RedactTools } from "./document-tools"

const PANELS: Record<Id, (p: { tab: Tab }) => React.ReactNode> = {
  comment: CommentTools, sign: SignTools, measure: MeasureTools, edit: EditTools, pages: PagesTools, form: FormTools, redact: RedactTools,
  protect: ProtectTools, export: ExportTools, compare: ComparePanel,
}
export function RightPanel({ tab, panel }: { tab: Tab; panel: Id }) {
  const Body = PANELS[panel]
  const history = useStore((s) => s.prefs.history && s.prefs.history_side === "right")
  return (
    <aside data-panel="right" aria-label={byId[`open.${panel}`].label} className="bg-sidebar flex w-[var(--panel)] shrink-0 flex-col border-l">
      <PanelHeader title={byId[`open.${panel}`].label} onClose={() => toggleRight(panel)} />
      <ScrollArea className="min-h-0 flex-1"><Body tab={tab} /></ScrollArea>
      {history && panel !== "compare" && <History tab={tab} />}
    </aside>
  )
}
