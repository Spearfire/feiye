import { Copy, Eraser, Plus, Trash2 } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { ColorPicker } from "@/components/color-picker"
import { IconButton, Row, Section, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { copyText } from "@/lib/clipboard"
import { addCount, countsIn } from "@/lib/counts"
import { attempt, change, setPrefs } from "@/lib/docs"
import { set, useStore, type Tab } from "@/lib/store"
import type { Color } from "@/lib/types"

export function Counter({ tab }: { tab: Tab }) {
  const own = useStore((s) => s.prefs.counts)
  const active = useStore((s) => s.tool === "count")
  const chosen = useStore((s) => s.counting)
  const [name, setName] = useState("")
  const all = countsIn(tab, own)
  const now = all.find((c) => c.name === chosen) ?? all[0]
  const total = all.reduce((n, c) => n + c.ids.length, 0)
  const start = (counting: string) => set({ tool: "count", counting, pending: null, editing: null })
  const add = () => {
    if (!name.trim()) return
    start(addCount(name.trim()).name)
    setName("")
  }
  const paint = async (color: Color) => {
    addCount(now.name)
    setPrefs({ counts: useStore.getState().prefs.counts.map((c) => (c.name === now.name ? { ...c, color } : c)) })
    if (now.ids.length) await change("annot.update", { ids: now.ids, patch: { color, fill: color } })
  }
  const copy = () => attempt(async () => {
    await copyText(all.map((c) => `${c.name}\t${c.ids.length}`).join("\n"))
    toast.success("Totals copied")
  })
  return (
    <Section title="Count" action={<IconButton icon={Copy} label="Copy the Totals" className="-mr-3" disabled={!total} onClick={() => void copy()} />}>
      <Row label="Add">
        <TextInput aria-label="What to Count" className="flex-1" placeholder="Doors" maxLength={40} value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
        <IconButton icon={Plus} label="Start Counting" disabled={!name.trim()} onClick={add} />
      </Row>
      {all.length > 0 && (
        <ToggleGroup type="single" variant="outline" spacing={1} className="grid w-full" aria-label="Counting" value={active ? now.name : ""} onValueChange={(c) => (c ? start(c) : set({ tool: "select" }))}>
          {all.map((c) => (
            <ToggleGroupItem key={c.name} value={c.name} aria-label={`${c.name}, ${c.ids.length}`} className="min-w-0 justify-start gap-2 font-normal">
              <span className="size-3 shrink-0 rounded-full" style={{ background: c.color }} />
              <span className="min-w-0 flex-1 truncate text-left">{c.name}</span>
              <span className="font-medium tabular-nums">{c.ids.length.toLocaleString()}</span>
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      )}
      {now && active && (
        <>
          <Row label="Color"><ColorPicker label="Color" value={now.color} onChange={(c) => void paint(c)} /></Row>
          {now.ids.length ? (
            <Button variant="outline" onClick={() => void change("annot.delete", { ids: now.ids })}><Eraser />Remove These Marks</Button>
          ) : (
            <Button variant="outline" onClick={() => {
              setPrefs({ counts: own.filter((c) => c.name !== now.name) })
              set({ tool: "select" })
            }}><Trash2 />Remove from the List</Button>
          )}
        </>
      )}
    </Section>
  )
}
