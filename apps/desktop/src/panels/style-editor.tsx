import { AlignCenter, AlignLeft, AlignRight, Bold, Italic, Lock, LockOpen, Trash2 } from "lucide-react"
import { Choice, ColorPicker, IconButton, NumberInput, Row, Section } from "@/components/parts"
import { Slider } from "@/components/ui/slider"
import { useEffect, useState } from "react"
import { Button } from "@/components/ui/button"
import { call } from "@/lib/host"
import { replacePicture } from "@/viewer/page-menu"
import { deleteSelected } from "@/lib/actions"
import { attempt, change, setPrefs } from "@/lib/docs"
import { get, styleFor, useStore, type Style, type Tab } from "@/lib/store"
import type { ContentObject, LineEnd } from "@/lib/types"
import { KIND } from "./comments"

export const FONTS = [["sans", "Sans Serif"], ["serif", "Serif"], ["mono", "Monospace"]] as const
const TEXT = ["textbox", "callout", "typewriter", "add-text", "date"]
const STROKE = ["ink", "line", "arrow", "square", "circle", "polygon", "polyline", "cloud", "distance", "perimeter", "area", "angle", "textbox", "callout"]
const FILL = ["square", "circle", "polygon", "cloud", "textbox", "callout", "area", "redact"]
const ENDS = ["line", "arrow", "polyline", "distance", "perimeter", "angle"]
const NO_COLOR = ["typewriter", "add-text", "date", "select", "hand", "eraser", "stamp", "snapshot", "zoom", "edit-content", "add-image", "crop", "link"]
const END_NAMES: [LineEnd, string][] = [
  ["none", "None"], ["open_arrow", "Open Arrow"], ["closed_arrow", "Arrow"], ["circle", "Circle"], ["square", "Square"], ["diamond", "Diamond"],
  ["butt", "Bar"], ["slash", "Slash"], ["open_arrow_reversed", "Open Arrow, Reversed"], ["closed_arrow_reversed", "Arrow, Reversed"],
]

/** Edits the selected annotation, or the defaults of the current tool when nothing is selected. */
export function StyleEditor({ tab }: { tab: Tab }) {
  const tool = useStore((s) => s.tool)
  const prefs = useStore((s) => s.prefs)
  const chosen = tab.annots?.filter((a) => tab.selected.includes(a.id)) ?? []
  const one = chosen[0]
  // Signatures are stamps too, but should not lend their look to them.
  const kind = one?.kind === "stamp" && one.subject === "Signature" ? "signature" : (one?.kind ?? tool)
  if (!one && ["select", "hand", "eraser", "snapshot", "zoom"].includes(tool)) return null

  const content = tab.selected.find((s) => s.startsWith("content:"))
  if (content && tool === "edit-content") return <ContentStyle key={content} tab={tab} id={content} />
  if (["edit-content", "add-image", "crop", "link"].includes(kind)) return null

  const fallback = styleFor(prefs, kind)
  const style: Style = one
    ? {
        color: one.color ?? fallback.color, fill: one.fill, opacity: one.opacity, width: one.width, dash: one.dash,
        line_ends: one.line_ends ?? ["none", "none"], font: one.font ?? fallback.font, font_size: one.font_size ?? fallback.font_size,
        text_color: one.text_color ?? fallback.text_color, align: one.align ?? "left", rotation: one.rotation ?? 0,
      }
    : fallback
  const apply = async (patch: Partial<Style>) => {
    // The next thing drawn looks like the last thing styled.
    setPrefs({ styles: { ...get().prefs.styles, [kind]: { ...get().prefs.styles[kind], ...patch } } })
    const ids = chosen.filter((a) => !a.locked && a.editable).map((a) => a.id)
    if (ids.length) await change("annot.update", { ids, patch })
  }
  const has = (list: string[]) => list.includes(kind)
  const title = one ? (chosen.length > 1 ? `${chosen.length} items` : KIND[one.kind][0]) : "Appearance"
  return (
    <Section title={title} action={one && (
      <div className="-mr-3 flex">
        <IconButton icon={one.locked ? Lock : LockOpen} label={one.locked ? "Unlock" : "Lock"} onClick={async () => {
          await change("annot.update", { ids: chosen.map((a) => a.id), patch: { locked: !one.locked } })
        }} />
        <IconButton icon={Trash2} label="Delete" keys="Delete" disabled={one.locked} onClick={() => void deleteSelected()} />
      </div>
    )}>
      {!has(NO_COLOR) && <Row label={has(["textbox", "callout"]) ? "Border" : "Color"}><ColorPicker label="Color" value={style.color} onChange={(color) => void apply({ color })} /></Row>}
      {has(FILL) && <Row label="Fill"><ColorPicker label="Fill" none value={style.fill} onChange={(fill) => void apply({ fill })} /></Row>}
      {has(TEXT) && (
        <>
          <Row label="Text Color"><ColorPicker label="Text Color" value={style.text_color} onChange={(text_color) => void apply({ text_color })} /></Row>
          <Row label="Font"><Choice label="Font" value={style.font.family} onChange={(family) => void apply({ font: { ...style.font, family } })} options={FONTS} /></Row>
          <Row label="Size"><NumberInput label="Font Size" unit="pt" min={4} max={400} value={style.font_size} onChange={(font_size) => void apply({ font_size })} /></Row>
          <Row label="Style">
            <div className="flex w-full justify-between">
              <IconButton icon={Bold} label="Bold" pressed={style.font.bold} onClick={() => void apply({ font: { ...style.font, bold: !style.font.bold } })} />
              <IconButton icon={Italic} label="Italic" pressed={style.font.italic} onClick={() => void apply({ font: { ...style.font, italic: !style.font.italic } })} />
              {([["left", AlignLeft], ["center", AlignCenter], ["right", AlignRight]] as const).map(([a, icon]) => (
                <IconButton key={a} icon={icon} label={`Align ${a}`} pressed={style.align === a} onClick={() => void apply({ align: a })} />
              ))}
            </div>
          </Row>
        </>
      )}
      {has(STROKE) && (
        <>
          <Row label="Thickness"><NumberInput label="Thickness" unit="pt" min={0} max={100} step={0.5} value={style.width} onChange={(width) => void apply({ width })} /></Row>
          {kind !== "ink" && <Row label="Line Style"><Choice label="Line Style" value={style.dash} onChange={(dash) => void apply({ dash })} options={[["solid", "Solid"], ["dashed", "Dashed"], ["dotted", "Dotted"]]} /></Row>}
        </>
      )}
      {has(ENDS) && (["Start", "End"] as const).map((l, i) => (
        <Row key={l} label={l}><Choice label={`Line ${l.toLowerCase()}`} value={style.line_ends[i]} onChange={(v) => void apply({ line_ends: i ? [style.line_ends[0], v] : [v, style.line_ends[1]] })} options={END_NAMES} /></Row>
      ))}
      {has(["stamp", "signature", "initials"]) && <Row label="Angle"><NumberInput label="Angle" unit="°" min={-360} max={360} step={15} value={style.rotation} onChange={(rotation) => void apply({ rotation })} /></Row>}
      {!has(["select", "redact", "note", "file", "caret", "typewriter", "add-text", "edit-content", "add-image", "crop", "link", "date", "check", "cross", "dot"]) && <Opacity value={style.opacity} onChange={(opacity) => void apply({ opacity })} />}
    </Section>
  )
}
export function Opacity({ value, onChange, label = "Opacity" }: { value: number; onChange: (v: number) => void; label?: string }) {
  const [live, setLive] = useState<number | null>(null)
  const v = live ?? value
  return (
    <Row label={label}>
      <Slider aria-label={label} className="flex-1" min={0.05} max={1} step={0.05} value={[v]} onValueChange={([x]) => setLive(x)} onValueCommit={([x]) => (setLive(null), onChange(x))} />
      <span className="h-7 w-9 shrink-0 text-right text-xs leading-7 tabular-nums">{Math.round(v * 100)}%</span>
    </Row>
  )
}

/** Look of text, or the source of a picture, that belongs to the page itself. */
function ContentStyle({ tab, id }: { tab: Tab; id: string }) {
  const [o, setO] = useState<ContentObject | null>(null)
  const [, at, ...rest] = id.split(":")
  const page = +at
  const item = rest.join(":")
  useEffect(() => {
    let live = true
    void attempt(() => call<ContentObject[]>("content.objects", { doc: tab.id, page })).then((l) => live && setO(l?.find((x) => x.id === item) ?? null))
    return () => {
      live = false
    }
  }, [tab.id, tab.doc.revision, page, item])
  if (!o?.editable) return null
  if (o.kind !== "text")
    return <Section title="Picture"><Button variant="outline" onClick={() => void replacePicture(page, o.id)}>Replace Picture</Button></Section>
  const font = o.font ?? { family: "sans", bold: false, italic: false }
  const apply = (patch: object) => void change("content.edit_text", { page, id: o.id, text: o.text, font, size: o.size, color: o.color, ...patch })
  return (
    <Section title="Text">
      <Row label="Color"><ColorPicker label="Text Color" value={o.color ?? "#000000"} onChange={(color) => apply({ color })} /></Row>
      <Row label="Font"><Choice label="Font" value={font.family} onChange={(family) => apply({ font: { ...font, family } })} options={FONTS} /></Row>
      <Row label="Size"><NumberInput label="Font Size" unit="pt" min={1} max={400} value={o.size ?? 12} onChange={(size) => apply({ size })} /></Row>
      <Row label="Style">
        <IconButton icon={Bold} label="Bold" pressed={font.bold} onClick={() => apply({ font: { ...font, bold: !font.bold } })} />
        <IconButton icon={Italic} label="Italic" pressed={font.italic} onClick={() => apply({ font: { ...font, italic: !font.italic } })} />
      </Row>
    </Section>
  )
}
