import { byId, toggleLeft } from "@/lib/actions"
import type { LeftPanel as Id, Tab } from "@/lib/store"
import { AttachmentsPanel, LayersPanel, SignaturesPanel } from "./document-parts"
import { CommentsPanel } from "./comments"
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
  return (
    <aside data-panel="left" aria-label={byId[`panel.${panel}`].label} className="bg-sidebar flex w-[var(--panel)] shrink-0 flex-col border-r">
      <PanelHeader title={byId[`panel.${panel}`].label} onClose={() => toggleLeft(panel)} />
      <Body key={tab.id} tab={tab} />
    </aside>
  )
}
