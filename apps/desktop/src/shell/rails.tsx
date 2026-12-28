import {
  Bookmark, FileOutput, GitCompareArrows, Images, Layers, LayoutGrid, MessageSquare, MessageSquarePlus, Paperclip, PenLine, Ruler,
  Search, ShieldCheck, Signature, SquareDashedMousePointer, SquarePen, TextCursorInput, type LucideIcon,
} from "lucide-react"
import { memo } from "react"
import { IconButton } from "@/components/parts"
import { byId, toggleLeft, toggleRight } from "@/lib/actions"
import { useStore, type LeftPanel, type RightPanel } from "@/lib/store"

const LEFT: [LeftPanel, LucideIcon][] = [
  ["pages", Images], ["outline", Bookmark], ["search", Search], ["comments", MessageSquare], ["attachments", Paperclip], ["layers", Layers], ["signatures", Signature],
]
const RIGHT: [RightPanel, LucideIcon][] = [
  ["comment", MessageSquarePlus], ["sign", PenLine], ["edit", SquarePen], ["pages", LayoutGrid], ["form", TextCursorInput],
  ["redact", SquareDashedMousePointer], ["measure", Ruler], ["protect", ShieldCheck], ["export", FileOutput], ["compare", GitCompareArrows],
]
const rail = "bg-sidebar flex w-[var(--rail)] shrink-0 flex-col items-center gap-1 overflow-y-auto py-2 [scrollbar-width:none]"

export const LeftRail = memo(function LeftRail() {
  const open = useStore((s) => s.prefs.left)
  return (
    <nav aria-label="Navigation" className={`${rail} border-r`} data-rail="left">
      {LEFT.map(([p, icon]) => (
        <IconButton key={p} icon={icon} label={byId[`panel.${p}`].label} side="right" pressed={open === p} onClick={() => toggleLeft(p)} />
      ))}
    </nav>
  )
})
export const RightRail = memo(function RightRail() {
  const open = useStore((s) => s.prefs.right)
  const hidden = useStore((s) => s.prefs.hidden_tools)
  return (
    <nav aria-label="Tools" className={`${rail} border-l`} data-rail="right">
      {RIGHT.filter(([p]) => !hidden.includes(p)).map(([p, icon]) => (
        <IconButton key={p} icon={icon} label={byId[`open.${p}`].label} side="left" pressed={open === p} onClick={() => toggleRight(p)} />
      ))}
    </nav>
  )
})
