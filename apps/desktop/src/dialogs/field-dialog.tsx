import { ScrollArea } from "@/components/ui/scroll-area"
import { useState } from "react"
import { Check, Choice, ColorPicker, NumberInput, Row, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Textarea } from "@/components/ui/textarea"
import { change } from "@/lib/docs"
import type { Tab } from "@/lib/store"
import type { Field } from "@/lib/types"
import { closeIf, Labelled, Modal } from "./modal"

type Format = { type: string; [k: string]: any }
const DATES = ["yyyy-mm-dd", "dd/mm/yyyy", "mm/dd/yyyy", "d mmm yyyy", "mmmm d, yyyy", "dd.mm.yyyy"]
const PRESETS: Record<string, Format | null> = {
  none: null,
  number: { type: "number", decimals: 2, separator: 0, negative: 0, currency: "", prepend: true },
  percent: { type: "percent", decimals: 0, separator: 0 },
  date: { type: "date", pattern: "yyyy-mm-dd" },
  time: { type: "time", pattern: "HH:MM" },
  special: { type: "special", which: "phone" },
  mask: { type: "mask", mask: "" },
}

export function FieldDialog({ tab, id }: { tab: Tab; id: string }) {
  const field = tab.fields?.find((f) => f.id === id)
  const [p, setP] = useState<Partial<Field>>({})
  if (!field) return null
  const f = { ...field, ...p }
  const put = (patch: Partial<Field>) => setP({ ...p, ...patch })
  const text = f.kind === "text" || f.kind === "combo"
  const list = f.kind === "combo" || f.kind === "list"
  const format = f.format as Format | null | undefined
  const calc = !f.calculate ? "none" : "op" in f.calculate ? f.calculate.op : "expr"
  const numbers = tab.fields?.filter((x) => x.kind === "text" && x.name !== field.name).map((x) => x.name) ?? []
  const chosen = f.calculate && "op" in f.calculate ? f.calculate.fields : []
  /** Buttons of one group need different values, or choosing one would choose them all. */
  const distinct = (p: Partial<Field>) => {
    if (f.kind !== "radio") return p
    const taken = tab.fields!.filter((x) => x.id !== id && x.name === f.name).map((x) => x.on_value)
    if (!taken.includes(f.on_value)) return p
    let n = 2
    while (taken.includes(`${f.on_value}${n}`)) n++
    return { ...p, on_value: `${f.on_value}${n}` }
  }
  return (
    <Modal title="Field properties" width={520} action="Save" disabled={!Object.keys(p).length} onAction={async () => closeIf(await change("form.update", { id, patch: distinct(p) }))}
      extra={<Button type="button" variant="outline" className="min-w-20" onClick={() => void change("form.delete", { ids: [id] }).then(closeIf)}>Delete</Button>}>
      <Tabs defaultValue="general" className="h-96 gap-4">
        <TabsList className={`grid w-full ${text ? "grid-cols-4" : list ? "grid-cols-3" : "grid-cols-2"}`}>
          <TabsTrigger value="general">General</TabsTrigger><TabsTrigger value="look">Appearance</TabsTrigger>
          {list && <TabsTrigger value="options">Choices</TabsTrigger>}
          {text && <TabsTrigger value="format">Format</TabsTrigger>}
          {f.kind === "text" && <TabsTrigger value="calc">Calculate</TabsTrigger>}
        </TabsList>
        <TabsContent value="general" className="grid content-start gap-3">
          <Row label="Name"><TextInput aria-label="Name" value={f.name} onChange={(e) => put({ name: e.target.value })} /></Row>
          <Row label="Hint"><TextInput aria-label="Hint" value={f.label} onChange={(e) => put({ label: e.target.value })} /></Row>
          {(f.kind === "checkbox" || f.kind === "radio") && <Row label="Value when chosen"><TextInput aria-label="Value when chosen" value={f.on_value ?? ""} onChange={(e) => put({ on_value: e.target.value })} /></Row>}
          <Check label="Required" checked={f.required} onChange={(required) => put({ required })} />
          <Check label="Read only" checked={f.read_only} onChange={(read_only) => put({ read_only })} />
          {f.kind === "text" && (
            <>
              <Check label="Several lines" checked={f.multiline} onChange={(multiline) => put({ multiline, comb: false })} />
              <Check label="Hide what is typed" checked={f.password} onChange={(password) => put({ password })} />
              <Check label="One box per character" checked={f.comb} disabled={!f.max_len || f.multiline} onChange={(comb) => put({ comb })} />
              <Row label="Longest answer"><NumberInput label="Longest answer" min={0} max={32000} value={f.max_len ?? 0} onChange={(v) => put({ max_len: v ? Math.round(v) : null })} /></Row>
            </>
          )}
          {f.kind === "combo" && <Check label="Allow other answers" checked={f.editable} onChange={(editable) => put({ editable })} />}
          {f.kind === "list" && <Check label="Allow several choices" checked={f.multi_select} onChange={(multi_select) => put({ multi_select })} />}
        </TabsContent>
        <TabsContent value="look" className="grid content-start gap-3">
          <Row label="Text size"><NumberInput label="Text size" unit="pt" min={0} max={144} value={f.font_size} onChange={(font_size) => put({ font_size })} /></Row>
          <p className="text-muted-foreground -mt-1 text-right text-xs">0 adjusts to the field</p>
          <Row label="Align"><Choice label="Align" value={f.align} onChange={(align) => put({ align })} options={[["left", "Left"], ["center", "Center"], ["right", "Right"]]} /></Row>
          <Row label="Text color"><ColorPicker label="Text color" value={f.text_color} onChange={(text_color) => put({ text_color })} /></Row>
          <Row label="Fill"><ColorPicker label="Fill" none value={f.fill_color} onChange={(fill_color) => put({ fill_color })} /></Row>
          <Row label="Border"><ColorPicker label="Border" none value={f.border_color} onChange={(border_color) => put({ border_color })} /></Row>
          <Row label="Border width"><NumberInput label="Border width" unit="pt" min={0} max={12} step={0.5} value={f.border_width} onChange={(border_width) => put({ border_width })} /></Row>
        </TabsContent>
        {list && (
          <TabsContent value="options">
            <Labelled label="One choice per line"><Textarea aria-label="Choices" className="h-64 resize-none" value={f.options.map((o) => o.label).join("\n")}
              onChange={(e) => put({ options: e.target.value.split("\n").map((l, i) => ({ label: l, value: field.options[i]?.label === l ? field.options[i].value : l })) })} /></Labelled>
          </TabsContent>
        )}
        {text && (
          <TabsContent value="format" className="grid content-start gap-3">
            <Row label="Accept"><Choice label="Format" value={format?.type ?? "none"} onChange={(t) => put({ format: PRESETS[t] })} options={[["none", "Anything"], ["number", "Number"], ["percent", "Percentage"], ["date", "Date"], ["time", "Time"], ["special", "Phone or postal code"], ["mask", "Custom pattern"]]} /></Row>
            {(format?.type === "number" || format?.type === "percent") && (
              <>
                <Row label="Decimals"><NumberInput label="Decimals" min={0} max={10} value={format.decimals} onChange={(d) => put({ format: { ...format, decimals: Math.round(d) } })} /></Row>
                <Row label="Looks like"><Choice label="Separators" value={format.separator as number} onChange={(separator) => put({ format: { ...format, separator } })} options={[[0, "1,234.56"], [1, "1234.56"], [2, "1.234,56"], [3, "1234,56"], [4, "1'234.56"]]} /></Row>
                {format.type === "number" && <Row label="Currency"><TextInput aria-label="Currency" placeholder="None" value={format.currency ?? ""} onChange={(e) => put({ format: { ...format, currency: e.target.value } })} /></Row>}
              </>
            )}
            {format?.type === "date" && <Row label="Pattern"><Choice label="Date pattern" value={format.pattern as string} onChange={(pattern) => put({ format: { ...format, pattern } })} options={[...new Set([...DATES, format.pattern as string])].map((d) => [d, d] as const)} /></Row>}
            {format?.type === "time" && <Row label="Pattern"><Choice label="Time pattern" value={format.pattern as string} onChange={(pattern) => put({ format: { ...format, pattern } })} options={[...new Set(["HH:MM", "h:MM tt", "HH:MM:ss", "h:MM:ss tt", format.pattern as string])].map((d) => [d, d] as const)} /></Row>}
            {format?.type === "special" && <Row label="Kind"><Choice label="Kind" value={format.which as string} onChange={(which) => put({ format: { ...format, which } })} options={[["phone", "US phone number"], ["zip", "US ZIP code"], ["zip4", "US ZIP+4"], ["ssn", "US social security"]]} /></Row>}
            {format?.type === "mask" && <><Row label="Pattern"><TextInput aria-label="Pattern" value={format.mask} onChange={(e) => put({ format: { ...format, mask: e.target.value } })} /></Row><p className="text-muted-foreground text-xs">9 is a digit, A a letter, O either, X anything.</p></>}
            {format?.type === "number" && (
              <Row label="Between"><Limit label="Lowest" value={f.range?.[0]} onChange={(v) => put({ range: [v, f.range?.[1] ?? null] })} />
                <Limit label="Highest" value={f.range?.[1]} onChange={(v) => put({ range: [f.range?.[0] ?? null, v] })} /></Row>
            )}
          </TabsContent>
        )}
        {f.kind === "text" && (
          <TabsContent value="calc" className="flex min-h-0 flex-col"><ScrollArea className="-mx-4 -my-2"><div className="grid content-start gap-3 px-4 py-2">
            <Row label="Value is"><Choice label="Calculation" value={calc} onChange={(c) => put({ calculate: c === "none" ? null : c === "expr" ? { expr: "" } : { op: c, fields: chosen } })} options={[["none", "Typed in"], ["sum", "Sum of"], ["product", "Product of"], ["average", "Average of"], ["min", "Smallest of"], ["max", "Largest of"], ["expr", "A formula"]]} /></Row>
            {calc === "expr" && <><TextInput aria-label="Formula" placeholder="price * quantity" value={(f.calculate as { expr: string }).expr} onChange={(e) => put({ calculate: { expr: e.target.value } })} /><p className="text-muted-foreground text-xs">Use field names with + - * / and brackets.</p></>}
            {calc !== "none" && calc !== "expr" && numbers.map((n) => <Check key={n} label={n} checked={chosen.includes(n)} onChange={(v) => put({ calculate: { op: calc, fields: v ? [...chosen, n] : chosen.filter((x) => x !== n) } })} />)}
            {f.has_custom_script && <p className="text-muted-foreground text-xs text-pretty">This field carries its own script. Feiye does not run scripts it does not recognize.</p>}
          </div></ScrollArea></TabsContent>
        )}
      </Tabs>
    </Modal>
  )
}

/** A number that may be left out. Keeps half-typed text such as "-" or "2.". */
function Limit({ label, value, onChange }: { label: string; value?: number | null; onChange: (v: number | null) => void }) {
  const [text, setText] = useState(value == null ? "" : String(value))
  const bad = !!text.trim() && Number.isNaN(+text)
  return (
    <TextInput aria-label={label} aria-invalid={bad} placeholder="Any" value={text} onChange={(e) => {
      const t = e.target.value
      setText(t)
      if (!t.trim()) onChange(null)
      else if (!Number.isNaN(+t)) onChange(+t)
    }} />
  )
}
