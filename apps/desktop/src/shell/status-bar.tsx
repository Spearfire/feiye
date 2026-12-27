import { Lock, ShieldAlert, X } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Progress } from "@/components/ui/progress"
import { call } from "@/lib/host"
import { useStore, type Tab } from "@/lib/store"
import { byId } from "@/lib/actions"

const HINTS: Partial<Record<string, string>> = {
  polygon: "Click to add corners. Double-click or press Enter to finish.",
  polyline: "Click to add points. Double-click or press Enter to finish.",
  perimeter: "Click to add points. Double-click or press Enter to finish.",
  area: "Click to add corners. Double-click or press Enter to finish.",
  calibrate: "Drag along something whose real length you know. Hold Shift for a straight line.",
  callout: "Drag from what you want to point at to where the text should go.",
  "edit-content": "Double-click text to edit it. Drag to move. Press Delete to remove.",
  blur: "Drag over an area. The content underneath is permanently removed.",
  pixelate: "Drag over an area. The content underneath is permanently removed.",
  signature: "Click where the signature should go.",
  stamp: "Click where the stamp should go.",
}

export function StatusBar({ tab }: { tab: Tab }) {
  const jobs = useStore((s) => s.jobs)
  const tool = useStore((s) => s.tool)
  const units = useStore((s) => s.prefs.units)
  const g = tab.geometry[tab.view.page]
  const k = { mm: 25.4 / 72, in: 1 / 72, pt: 1 }[units]
  const f = (v: number) => (v * k).toFixed(units === "in" ? 2 : 0)
  const job = jobs[0]
  return (
    <footer className="bg-sidebar text-muted-foreground centre-line h-[var(--status)] shrink-0 border-t px-4 [--mid:320px] text-[0.6875rem]" data-bar="status">
      <span className="truncate pr-4">{HINTS[tool] ?? (tool !== "select" ? `${byId[`tool.${tool}`]?.label ?? "Drag on the page"}. Press Esc to stop.` : "")}</span>
      <div data-center className="flex w-80 items-center justify-center gap-2">
        {job && (
          <>
            <span className="truncate">{job.label}</span>
            <Progress className="h-2 w-28" value={job.total ? (job.done / job.total) * 100 : undefined} />
            <Button variant="ghost" size="icon-xs" aria-label="Cancel" onClick={() => void call("job.cancel", { id: job.id })}><X /></Button>
          </>
        )}
      </div>
      <div className="flex items-center justify-end gap-3">
        {tab.doc.security && (
          <span className="flex items-center gap-1" title={tab.doc.security.owner ? "Password protected. You have full access." : "Password protected. Some actions are not allowed."}>
            {tab.doc.security.owner ? <Lock className="size-3" /> : <ShieldAlert className="size-3" />}Protected
          </span>
        )}
        {g && <span className="w-words text-right tabular-nums">{f(g.width)} × {f(g.height)} {units}</span>}
      </div>
    </footer>
  )
}
