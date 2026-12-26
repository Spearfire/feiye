import { byId, toggleRight } from "@/lib/actions"
import type { RightPanel as Id, Tab } from "@/lib/store"
import { PanelHeader } from "./left"
import { CommentTools, MeasureTools, SignTools } from "./markup-tools"
import { ComparePanel, EditTools, ExportTools, FormTools, PagesTools, ProtectTools, RedactTools } from "./document-tools"

const PANELS: Record<Id, (p: { tab: Tab }) => React.ReactNode> = {
  comment: CommentTools, sign: SignTools, measure: MeasureTools, edit: EditTools, pages: PagesTools, form: FormTools, redact: RedactTools,
  protect: ProtectTools, export: ExportTools, compare: ComparePanel,
}
export function RightPanel({ tab, panel }: { tab: Tab; panel: Id }) {
  const Body = PANELS[panel]
  return (
    <aside data-panel="right" aria-label={byId[`open.${panel}`].label} className="bg-background flex w-[var(--panel)] shrink-0 flex-col border-l">
      <PanelHeader title={byId[`open.${panel}`].label} onClose={() => toggleRight(panel)} />
      <div className="min-h-0 flex-1 overflow-y-auto"><Body tab={tab} /></div>
    </aside>
  )
}
