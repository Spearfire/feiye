import { byId, toggleLeft } from "@/lib/actions"
import { useStore, type LeftPanel as Id, type Tab } from "@/lib/store"
import { AttachmentsPanel, LayersPanel, SignaturesPanel } from "./document-parts"
import { CommentsPanel } from "./comments"
import { History } from "./history"
import { OutlinePanel } from "./outline"
import { SearchPanel } from "./search"
import { PagesPanel } from "./pages"
import { PanelHeader } from "./panel"

const PANELS: Record<Id, (p: { tab: Tab }) => React.ReactNode> = {
  pages: PagesPanel, outline: OutlinePanel, search: SearchPanel, comments: CommentsPanel,
  attachments: AttachmentsPanel, layers: LayersPanel, signatures: SignaturesPanel,
}
export function LeftPanel({ tab, panel }: { tab: Tab; panel: Id }) {
  const Body = PANELS[panel]
  const history = useStore((s) => s.prefs.history && s.prefs.history_side === "left" && s.prefs.right !== "compare")
  return (
    <aside data-panel="left" aria-label={byId[`panel.${panel}`].label} className="bg-sidebar flex w-[var(--panel)] shrink-0 flex-col border-r">
      <PanelHeader title={byId[`panel.${panel}`].label} onClose={() => toggleLeft(panel)} />
      <Body key={tab.id} tab={tab} />
      {history && <History tab={tab} />}
    </aside>
  )
}
