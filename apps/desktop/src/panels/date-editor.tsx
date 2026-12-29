import { CalendarDays } from "lucide-react"
import { useState } from "react"
import { GroupedChoice, Row, Section } from "@/components/parts"
import { Calendar } from "@/components/ui/calendar"
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group"
import { Popover, PopoverAnchor, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { DATE_FORMATS, readDate, writeDate } from "@/lib/dates"
import { change, setPrefs } from "@/lib/docs"
import { set, useStore, type Tab } from "@/lib/store"

export function DateEditor({ tab }: { tab: Tab }) {
  const tool = useStore((s) => s.tool)
  const format = useStore((s) => s.prefs.date_format)
  const last = useStore((s) => s.date)
  const [typed, setTyped] = useState<string | null>(null)
  const [open, setOpen] = useState(false)
  const chosen = tab.annots?.filter((a) => a.subject === "Date" && tab.selected.includes(a.id)) ?? []
  if (tool !== "date" && !chosen.length) return null

  const date = (chosen[0] && readDate(chosen[0].contents, format)) ?? last ?? new Date()
  const text = chosen[0]?.contents ?? writeDate(date, format)
  const apply = (d: Date, f = format) => {
    set({ date: d })
    if (f !== format) setPrefs({ date_format: f })
    const ids = chosen.filter((a) => !a.locked && a.editable && a.contents !== writeDate(d, f)).map((a) => a.id)
    if (ids.length) void change("annot.update", { ids, patch: { contents: writeDate(d, f) } })
  }
  const enter = () => {
    const d = typed == null ? null : readDate(typed, format)
    setTyped(null)
    if (d) apply(d)
  }
  return (
    <Section title="Date">
      <Row label="Date">
        <Popover open={open} onOpenChange={setOpen}>
          <PopoverAnchor asChild>
            <InputGroup>
              <InputGroupInput aria-label="Date" value={typed ?? text} aria-invalid={typed != null && !readDate(typed, format)} onFocus={(e) => e.target.select()} onChange={(e) => setTyped(e.target.value)} onBlur={enter} onKeyDown={(e) => e.key === "Enter" && enter()} />
              <InputGroupAddon align="inline-end">
                <PopoverTrigger asChild><InputGroupButton size="icon-xs" aria-label="Choose from a Calendar" title="Choose from a Calendar"><CalendarDays /></InputGroupButton></PopoverTrigger>
              </InputGroupAddon>
            </InputGroup>
          </PopoverAnchor>
          <PopoverContent align="end" className="w-auto p-0">
            <Calendar className="[&_th]:leading-4" mode="single" required captionLayout="dropdown" startMonth={new Date(1900, 0)} endMonth={new Date(2100, 11)} defaultMonth={date} selected={date} onSelect={(d) => (setOpen(false), setTyped(null), apply(d))} />
          </PopoverContent>
        </Popover>
      </Row>
      <Row label="Format"><GroupedChoice label="Date Format" value={format} groups={DATE_FORMATS} onChange={(f) => apply(date, f)} /></Row>
    </Section>
  )
}
