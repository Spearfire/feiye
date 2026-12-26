import {
  ArrowUpRight, Baseline, Check, Circle, CircleDot, Cloud, CornerDownLeft, Eraser, Highlighter, ImagePlus, Minus, MessageSquare, MessageSquareQuote, MoveHorizontal,
  Paperclip, Pencil, PenLine, Pentagon, Plus, Replace, Ruler, Signature, Square, SquareDashed, Spline, Strikethrough, Trash2, Type, Underline, Waves, X, CalendarDays,
  type LucideIcon,
} from "lucide-react"
import { useEffect, useState } from "react"
import { Check as CheckBox, Choice, IconButton, NumberInput, Row, Section } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { Toggle } from "@/components/ui/toggle"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { byId, openDialog, pickTool, runAction } from "@/lib/actions"
import { attempt, IMAGES, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { set, useStore, type Tab, type Tool } from "@/lib/store"
import { imageAspect, loadSignatures, removeSignature, useSignature, type SavedSignature } from "@/tools/signatures"
import { StyleEditor } from "./style-editor"

export type ToolItem = [Tool, string, LucideIcon]
/** Even grid of tools; every cell is the same size in every panel. */
export function ToolGrid({ items, columns = 4 }: { items: ToolItem[]; columns?: number }) {
  const tool = useStore((s) => s.tool)
  return (
    <ToggleGroup type="single" variant="outline" spacing={1.5} className="grid w-full" style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`, gap: 6 }}
      value={tool} onValueChange={(t) => pickTool((t || tool) as Tool)}>
      {items.map(([t, label, Icon]) => {
        const letter = byId[`tool.${t}`]?.letter
        return (
          <ToggleGroupItem key={t} value={t} title={letter ? `${label} (${letter.toUpperCase()})` : label} className="h-14 w-full flex-col gap-1.5 px-0.5 text-[0.625rem]">
            <Icon />
            <span className="max-w-full truncate">{label}</span>
          </ToggleGroupItem>
        )
      })}
    </ToggleGroup>
  )
}
function Sticky() {
  const sticky = useStore((s) => s.sticky)
  return <CheckBox label="Keep the tool selected after use" checked={sticky} onChange={(sticky) => set({ sticky })} />
}

export function CommentTools({ tab }: { tab: Tab }) {
  return (
    <>
      <Section title="Text">
        <ToolGrid items={[
          ["highlight", "Highlight", Highlighter], ["underline", "Underline", Underline], ["strikeout", "Strike", Strikethrough], ["squiggly", "Squiggly", Waves],
          ["note", "Note", MessageSquare], ["textbox", "Text box", Type], ["callout", "Callout", MessageSquareQuote], ["typewriter", "Type", Baseline],
          ["caret", "Insert", CornerDownLeft], ["replace", "Replace", Replace], ["file", "Attach", Paperclip], ["eraser", "Eraser", Eraser],
        ]} />
      </Section>
      <Section title="Draw">
        <ToolGrid items={[
          ["ink", "Pencil", Pencil], ["line", "Line", Minus], ["arrow", "Arrow", ArrowUpRight], ["square", "Rectangle", Square],
          ["circle", "Oval", Circle], ["polygon", "Polygon", Pentagon], ["polyline", "Path", Spline], ["cloud", "Cloud", Cloud],
        ]} />
        <Sticky />
      </Section>
      <StyleEditor tab={tab} />
      <Stamps />
    </>
  )
}

interface StampInfo { id: string; label: string; category: string; svg: string }
function Stamps() {
  const [stamps, setStamps] = useState<StampInfo[]>([])
  const [category, setCategory] = useState("standard")
  const pending = useStore((s) => s.pending)
  const tool = useStore((s) => s.tool)
  useEffect(() => void attempt(async () => setStamps(await call<StampInfo[]>("annot.stamps"))), [])
  const custom = async () => {
    const [image_path] = await host.pickOpen({ title: "Choose a stamp image", filters: IMAGES })
    if (image_path) set({ tool: "stamp", pending: { image_path, aspect: await imageAspect(image_path) } })
  }
  return (
    <Section title="Stamps" action={<IconButton icon={ImagePlus} label="Stamp from an image" className="-mr-2.5" onClick={() => void custom()} />}>
      <Choice label="Stamp set" value={category} onChange={setCategory} options={[["standard", "Standard"], ["sign", "Sign here"], ["dynamic", "With name and date"]]} />
      <ToggleGroup type="single" variant="outline" className="grid w-full grid-cols-2" style={{ gap: 6 }} value={tool === "stamp" ? (pending?.stamp ?? "") : ""}
        onValueChange={(stamp) => set(stamp ? { tool: "stamp", pending: { stamp } } : { tool: "select", pending: null })}>
        {stamps.filter((s) => s.category === category).map((s) => (
          // The picture is the stamp's real artwork on paper white, so what you pick is what you place.
          <ToggleGroupItem key={s.id} value={s.id} aria-label={s.label} title={s.label} className="h-12 w-full bg-white! p-2 hover:bg-neutral-100! data-[state=on]:ring-2 data-[state=on]:ring-ring">
            <img src={`data:image/svg+xml,${encodeURIComponent(s.svg)}`} alt="" draggable={false} className="max-h-full max-w-full" />
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
    </Section>
  )
}

export function SignTools({ tab }: { tab: Tab }) {
  const [saved, setSaved] = useState<SavedSignature[]>([])
  const pending = useStore((s) => s.pending)
  const dialog = useStore((s) => s.dialog)
  useEffect(() => void loadSignatures().then(setSaved), [dialog])
  return (
    <>
      <Section title="Fill in">
        <ToolGrid items={[
          ["typewriter", "Text", Type], ["check", "Check", Check], ["cross", "Cross", X], ["dot", "Dot", CircleDot],
          ["date", "Date", CalendarDays], ["ink", "Draw", Pencil], ["circle", "Circle", Circle], ["line", "Line", Minus],
        ]} />
        <Sticky />
      </Section>
      <StyleEditor tab={tab} />
      <Section title="Signatures" action={<IconButton icon={Plus} label="Add a signature" className="-mr-2.5" onClick={() => openDialog({ kind: "sign-pad" })} />}>
        {!saved.length && <Button variant="outline" className="h-16" onClick={() => openDialog({ kind: "sign-pad" })}><Signature />Add your signature</Button>}
        {saved.map((s) => (
          <div key={s.id} className="group relative">
            <Toggle variant="outline" pressed={pending?.image_data === s.image} onPressedChange={() => useSignature(s)} aria-label={`Place ${s.kind}`} className="h-16 w-full bg-white! p-2 data-[state=on]:ring-2 data-[state=on]:ring-ring">
              <img src={`data:image/png;base64,${s.image}`} alt="" className="max-h-full max-w-full object-contain" />
            </Toggle>
            <IconButton icon={Trash2} label="Remove" variant="secondary" className="absolute top-1 right-1 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100" onClick={() => void removeSignature(s.id).then(setSaved)} />
          </div>
        ))}
        <FieldDescription>Pictures of signatures show intent but prove nothing. For a tamper-evident signature, use a certificate.</FieldDescription>
        <Button variant="outline" onClick={() => openDialog({ kind: "sign" })}><PenLine />Sign with a certificate</Button>
      </Section>
    </>
  )
}

export const UNITS: [string, string, number][] = [["mm", "Millimeters", 25.4 / 72], ["cm", "Centimeters", 2.54 / 72], ["m", "Meters", 0.0254 / 72], ["in", "Inches", 1 / 72], ["ft", "Feet", 1 / 864], ["pt", "Points", 1]]
export function MeasureTools({ tab }: { tab: Tab }) {
  const m = useStore((s) => s.prefs.measure)
  const tool = useStore((s) => s.tool)
  const unit = UNITS.find((u) => u[0] === m.unit) ?? UNITS[0]
  const ratio = m.scale / unit[2]
  const apply = (patch: Partial<typeof m>) => setPrefs({ measure: { ...m, ...patch } })
  return (
    <>
      <Section title="Measure">
        <ToolGrid columns={3} items={[["distance", "Distance", MoveHorizontal], ["perimeter", "Perimeter", Spline], ["area", "Area", SquareDashed]]} />
        <Sticky />
      </Section>
      <Section title="Scale">
        <Row label="Unit"><Choice label="Unit" value={unit[0]} onChange={(u) => apply({ unit: u, scale: ratio * UNITS.find((x) => x[0] === u)![2] })} options={UNITS.map(([u, l]) => [u, l] as const)} /></Row>
        <Row label="Scale, 1 to"><NumberInput label="Drawing scale" min={0.0001} max={1e6} value={ratio} onChange={(r) => apply({ scale: r * unit[2] })} /></Row>
        <Button variant={tool === "calibrate" ? "secondary" : "outline"} onClick={() => runAction("tool.calibrate")}><Ruler />Set from a known length</Button>
        <Row label="Decimals"><NumberInput label="Decimals" min={0} max={6} value={m.precision} onChange={(precision) => apply({ precision: Math.round(precision) })} /></Row>
      </Section>
      <StyleEditor tab={tab} />
    </>
  )
}
