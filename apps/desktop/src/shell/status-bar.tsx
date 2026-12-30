import { Lock, ShieldAlert } from "lucide-react"
import { useStore, type Tab } from "@/lib/store"
import { byId } from "@/lib/actions"

const HINTS: Partial<Record<string, string>> = {
  polygon: "Click to add corners. Click the first one again, or press Enter, to finish.",
  polyline: "Click to add points. Double-click or press Enter to finish.",
  perimeter: "Click to add points. Double-click or press Enter to finish.",
  distance: "Drag from one end to the other. Hold Shift for a straight line, Alt to ignore the drawing.",
  angle: "Click one end, then the corner, then the other end.",
  area: "Click to add corners. Click the first one again, or press Enter, to measure the area.",
  redact: "Drag over what should go. Nothing is removed until you apply the redactions.",
  blackout: "Drag over an area. Its content is removed right away and a black box takes its place.",
  whiteout: "Drag over an area. Its content is removed right away and a white box takes its place.",
  calibrate: "Drag along something whose real length you know. Hold Shift for a straight line.",
  callout: "Drag from what you want to point at to where the text should go.",
  "edit-content": "Double-click text to edit it. Drag to move. Press Delete to remove.",
  blur: "Drag over an area. The content underneath is permanently removed.",
  pixelate: "Drag over an area. The content underneath is permanently removed.",
  signature: "Click where the signature should go.",
  count: "Click on each thing to count it. Press Esc to stop.",
  detail: "Click where it should go. Press Esc to stop.",
  stamp: "Click where the stamp should go.",
}

export function StatusBar({ tab }: { tab: Tab }) {
  const tool = useStore((s) => s.tool)
  const units = useStore((s) => s.prefs.units)
  const g = tab.geometry[tab.view.page]
  const k = { mm: 25.4 / 72, in: 1 / 72, pt: 1 }[units]
  const f = (v: number) => (v * k).toFixed(units === "in" ? 2 : 0)
  return (
    <footer className="bg-sidebar text-muted-foreground flex h-[var(--status)] shrink-0 items-center justify-between gap-4 border-t px-4 text-[0.6875rem]" data-bar="status">
      <span className="truncate">{HINTS[tool] ?? (tool !== "select" ? `${byId[`tool.${tool}`]?.label ?? "Drag on the page"}. Press Esc to stop.` : "")}</span>
      <div className="flex shrink-0 items-center gap-3">
        {tab.doc.security && (
          <span className="flex items-center gap-1" title={tab.doc.security.owner ? "Password protected. You have full access." : "Password protected. Some actions are not allowed."}>
            {tab.doc.security.owner ? <Lock className="size-3" /> : <ShieldAlert className="size-3" />}Protected
          </span>
        )}
        {g && <span className="w-words text-right tabular-nums">{f(g.width * g.unit)} × {f(g.height * g.unit)} {units}</span>}
      </div>
    </footer>
  )
}
