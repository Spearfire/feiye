import { ChevronDown, ChevronUp, X } from "lucide-react"
import { useEffect, useRef } from "react"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { goToStep, setPrefs } from "@/lib/docs"
import { useStore, type Tab } from "@/lib/store"
import { cn } from "@/lib/utils"
import { useDocData } from "./document-parts"

const REMEMBERED = 200

export function History({ tab }: { tab: Tab }) {
  const folded = useStore((s) => s.prefs.history_folded)
  const history = useDocData<{ steps: string[]; at: number }>(tab, "doc.history")
  const current = useRef<HTMLButtonElement>(null)
  useEffect(() => void current.current?.scrollIntoView({ block: "nearest" }), [history, folded])
  if (!history) return null
  const { steps, at } = history
  return (
    <section aria-label="History" data-testid="history" className="flex shrink-0 flex-col">
      <header className="flex h-[var(--bar)] shrink-0 items-center gap-1 border-t pr-1 pl-4">
        <h3 className="flex-1 text-xs font-medium">History</h3>
        <IconButton icon={folded ? ChevronUp : ChevronDown} label={folded ? "Show the List" : "Hide the List"} side="top" onClick={() => setPrefs({ history_folded: !folded })} />
        <IconButton icon={X} label="Close History" side="top" onClick={() => setPrefs({ history: false })} />
      </header>
      {!folded && (
        <ScrollArea className="max-h-[204px] border-t [@media(max-height:719px)]:max-h-[120px]"><ol className="p-1">
          {[steps.length < REMEMBERED ? "Opened" : "Earlier Changes", ...steps].map((label, i) => (
            <li key={i}>
              <Button
                ref={i === at ? current : undefined}
                variant={i === at ? "secondary" : "ghost"}
                aria-current={i === at ? "step" : undefined}
                className={cn("w-full scroll-m-1 justify-start px-[calc(12px-var(--hair))] font-normal", i > at && "text-muted-foreground opacity-60")}
                onClick={() => i !== at && void goToStep(i)}
              >
                <span className="truncate">{label}</span>
              </Button>
            </li>
          ))}
        </ol></ScrollArea>
      )}
    </section>
  )
}
