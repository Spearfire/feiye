/** The document's edits, floating over a bottom corner of the page. */
import { ChevronDown, ChevronUp, X } from "lucide-react"
import { useEffect, useRef } from "react"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { goToStep, setPrefs } from "@/lib/docs"
import { useStore, type Tab } from "@/lib/store"
import { cn } from "@/lib/utils"
import { useDocData } from "@/panels/document-parts"

/** The engine forgets what is older. */
const REMEMBERED = 200

export function HistoryPane({ tab }: { tab: Tab }) {
  const right = useStore((s) => s.prefs.history_side === "right")
  const folded = useStore((s) => s.prefs.history_folded)
  const history = useDocData<{ steps: string[]; at: number }>(tab, "doc.history")
  const pane = useRef<HTMLElement>(null)
  const current = useRef<HTMLButtonElement>(null)
  const from = useRef<number | null>(null)
  useEffect(() => void current.current?.scrollIntoView({ block: "nearest" }), [history, folded])
  if (!history) return null
  const { steps, at } = history

  const drop = (e: React.PointerEvent) => {
    if (from.current == null) return
    from.current = null
    const [box, desk] = [pane.current!.getBoundingClientRect(), pane.current!.parentElement!.getBoundingClientRect()]
    pane.current!.style.translate = ""
    if (e.type === "pointerup") setPrefs({ history_side: box.left + box.width / 2 < desk.left + desk.width / 2 ? "left" : "right" })
  }
  return (
    <section ref={pane} aria-label="History" data-testid="history" className={cn("bg-popover text-popover-foreground absolute bottom-6 z-10 w-60 rounded-lg border shadow-md", right ? "right-6" : "left-6")}>
      <header
        title="Drag to the other corner"
        className="flex h-9 cursor-grab touch-none items-center gap-1 pr-1 pl-3 active:cursor-grabbing"
        onPointerDown={(e) => {
          if (e.button || (e.target as Element).closest("button")) return
          e.currentTarget.setPointerCapture(e.pointerId)
          from.current = e.clientX
        }}
        onPointerMove={(e) => {
          if (from.current != null) pane.current!.style.translate = `${Math.round(e.clientX - from.current)}px 0`
        }}
        onPointerUp={drop}
        onPointerCancel={drop}
      >
        <h3 className="flex-1 text-xs/relaxed font-medium">History</h3>
        <IconButton icon={folded ? ChevronUp : ChevronDown} label={folded ? "Show the List" : "Hide the List"} side="top" onClick={() => setPrefs({ history_folded: !folded })} />
        <IconButton icon={X} label="Close History" side="top" onClick={() => setPrefs({ history: false })} />
      </header>
      {!folded && (
        <ol className="max-h-[204px] overflow-y-auto border-t p-1">
          {[steps.length < REMEMBERED ? "Opened" : "Earlier Changes", ...steps].map((label, i) => (
            <li key={i}>
              <Button
                ref={i === at ? current : undefined}
                variant={i === at ? "secondary" : "ghost"}
                aria-current={i === at ? "step" : undefined}
                className={cn("w-full justify-start px-2 font-normal", i > at && "text-muted-foreground opacity-60")}
                onClick={() => i !== at && void goToStep(i)}
              >
                <span className="truncate">{label}</span>
              </Button>
            </li>
          ))}
        </ol>
      )}
    </section>
  )
}
