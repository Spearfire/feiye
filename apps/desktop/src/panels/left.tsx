import { X } from "lucide-react"
import { IconButton } from "@/components/parts"
import { byId, toggleLeft } from "@/lib/actions"
import type { LeftPanel as Id, Tab } from "@/lib/store"
import { AttachmentsPanel, LayersPanel, SignaturesPanel } from "./document-parts"
import { CommentsPanel } from "./comments"
import { OutlinePanel } from "./outline"
import { SearchPanel } from "./search"
import { ThumbsPanel } from "./thumbs"

const PANELS: Record<Id, (p: { tab: Tab }) => React.ReactNode> = {
  pages: ThumbsPanel, outline: OutlinePanel, search: SearchPanel, comments: CommentsPanel,
  attachments: AttachmentsPanel, layers: LayersPanel, signatures: SignaturesPanel,
}
export function LeftPanel({ tab, panel }: { tab: Tab; panel: Id }) {
  const Body = PANELS[panel]
  return (
    <aside data-panel="left" aria-label={byId[`panel.${panel}`].label} className="bg-background flex w-[var(--panel)] shrink-0 flex-col border-r">
      <PanelHeader title={byId[`panel.${panel}`].label} onClose={() => toggleLeft(panel)} />
      <Body key={tab.id} tab={tab} />
    </aside>
  )
}
export function PanelHeader({ title, onClose }: { title: string; onClose: () => void }) {
  return (
    <header className="flex h-[var(--bar)] shrink-0 items-center justify-between border-b pr-1.5 pl-4">
      <h2 className="text-[13px] font-semibold">{title}</h2>
      <IconButton icon={X} label="Close panel" onClick={onClose} />
    </header>
  )
}
