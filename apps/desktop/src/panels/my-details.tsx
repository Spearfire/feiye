import { ClipboardPen, SquarePen, UserRound } from "lucide-react"
import { IconButton, Section } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { openDialog, runAction } from "@/lib/actions"
import { complete, DETAILS } from "@/lib/details"
import { set, useStore, type Tab } from "@/lib/store"

export function MyDetails({ tab }: { tab: Tab }) {
  const saved = useStore((s) => s.prefs.details)
  const chosen = useStore((s) => (s.tool === "detail" ? s.detail : null))
  const all = complete(saved)
  const list = DETAILS.filter(([k]) => all[k])
  const edit = () => openDialog({ kind: "details" })
  if (!list.length) return <Section title="My Details"><Button variant="outline" onClick={edit}><UserRound />Add Your Details</Button></Section>
  return (
    <Section title="My Details" action={<IconButton icon={SquarePen} label="Edit My Details" className="-mr-3" onClick={edit} />}>
      {!!tab.fields?.length && <Button variant="outline" onClick={() => runAction("doc.fill_details")}><ClipboardPen />Fill In This Form</Button>}
      <ToggleGroup type="single" variant="outline" spacing={1} className="grid w-full grid-cols-2" aria-label="Details to Place" value={chosen ?? ""}
        onValueChange={(detail) => set(detail ? { tool: "detail", detail, pending: null, editing: null } : { tool: "select" })}>
        {list.map(([k, label]) => <ToggleGroupItem key={k} value={all[k]!} aria-label={label} title={`${label}: ${all[k]}`} className="min-w-0 justify-start font-normal"><span className="truncate">{all[k]}</span></ToggleGroupItem>)}
      </ToggleGroup>
    </Section>
  )
}
