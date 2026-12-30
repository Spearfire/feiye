import { Plus, Trash2 } from "lucide-react"
import { useEffect, useState } from "react"
import { ColorPicker } from "@/components/color-picker"
import { FontChoice } from "@/components/font-choice"
import { Check, Choice, IconButton, NumberInput, Row, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { Percent } from "@/panels/style-editor"
import { attempt, change, IMAGES } from "@/lib/docs"
import { call, host } from "@/lib/host"
import type { Tab } from "@/lib/store"
import type { Color, Link, Rect } from "@/lib/types"
import { fileName } from "@/lib/utils"
import { goTo } from "@/viewer/api"
import { close, closeIf, Labelled, Modal, usePageRange } from "./modal"

const POSITIONS = [["tl", "Top Left"], ["tc", "Top Center"], ["tr", "Top Right"], ["cl", "Middle Left"], ["center", "Center"], ["cr", "Middle Right"], ["bl", "Bottom Left"], ["bc", "Bottom Center"], ["br", "Bottom Right"]] as const
type Position = (typeof POSITIONS)[number][0]

export type Decor = "header_footer" | "watermark" | "background" | "bates"
const decorDefaults = (what: Decor) => ({
  font: "Inter", size: what === "watermark" ? 0 : 9, color: (what === "watermark" ? "#94a3b8" : what === "background" ? "#fef9c3" : "#111827") as Color,
  texts: { tl: "", tc: "", tr: "", bl: "", bc: "", br: "" }, text: "CONFIDENTIAL", image: null as string | null, opacity: what === "watermark" ? 0.3 : 1, angle: 45, scale: 50,
  position: (what === "bates" ? "br" : "center") as Position, behind: false, tile: false, margin: 28, prefix: "", suffix: "", digits: 6, start: 1,
})
export type DecorState = ReturnType<typeof decorDefaults>
export function useDecor(what: Decor) {
  const [state, setState] = useState(() => decorDefaults(what))
  const { font, size, color, texts, text, image, opacity, angle, scale, position, behind, tile, margin, prefix, suffix, digits, start } = state
  const put = (patch: Partial<DecorState>) => setState((s) => ({ ...s, ...patch }))
  const [last, setLast] = useState<keyof typeof texts>("bc")
  const style = { font: { family: font, bold: false, italic: false }, size, color }
  const spec = {
    header_footer: { title: "Header and Footer", ok: Object.values(texts).some((t) => t.trim()), args: { texts, ...style, start, margins: [margin, margin, margin, margin] } },
    watermark: { title: "Watermark", ok: !!(image || text.trim()), args: { ...(image ? { image_path: image, scale: scale / 100 } : { text, ...style }), opacity, angle, position, behind, tile } },
    background: { title: "Background", ok: true, args: { ...(image ? { image_path: image } : { color }), opacity } },
    bates: { title: "Bates Numbering", ok: true, args: { prefix, suffix, digits, start, position, ...style } },
  }[what]
  const pickImage = async () => put({ image: (await host.pickOpen({ title: "Choose an Image", filters: IMAGES }))[0] ?? null })
  const imageRow = (
    <Row label="Image">
      <Button type="button" variant="outline" className="flex-1 justify-start text-xs/relaxed font-normal" onClick={() => void pickImage()}><span className="truncate">{image ? fileName(image) : "Choose an Image"}</span></Button>
      {image && <Button type="button" variant="outline" onClick={() => put({ image: null })}>Remove</Button>}
    </Row>
  )
  const fontRows = (
    <>
      <Row label="Font"><FontChoice value={font} onChange={(font) => put({ font })} /></Row>
      <Row label="Size"><NumberInput label="Font Size" unit="pt" min={what === "watermark" ? 0 : 4} max={400} value={size} onChange={(size) => put({ size })} /></Row>
      {what === "watermark" && !size && <p className="text-muted-foreground -mt-2 text-right text-xs">0 fits the text to the page</p>}
      <Row label="Color"><ColorPicker label="Color" value={color} onChange={(color) => put({ color })} /></Row>
    </>
  )
  const ui = (
    <>
      {what === "header_footer" && (
        <>
          {([["Header", ["tl", "tc", "tr"]], ["Footer", ["bl", "bc", "br"]]] as const).map(([l, keys]) => (
            <Labelled key={l} label={l}>
              <div className="grid grid-cols-3 gap-2">
                {keys.map((k, i) => <TextInput key={k} aria-label={`${l} ${["left", "center", "right"][i]}`} placeholder={["Left", "Center", "Right"][i]} className={["text-left", "text-center", "text-right"][i]} value={texts[k]} onFocus={() => setLast(k)} onChange={(e) => put({ texts: { ...texts, [k]: e.target.value } })} />)}
              </div>
            </Labelled>
          ))}
          <div className="grid grid-cols-5 gap-3">
            {[["{page}", "Page"], ["{pages}", "Page Count"], ["{date}", "Date"], ["{title}", "Title"], ["{file}", "File Name"]].map(([t, l]) => (
              <Button key={t} type="button" variant="outline" className="px-0 text-xs font-normal" onClick={() => put({ texts: { ...texts, [last]: texts[last] + t } })}>{l}</Button>
            ))}
          </div>
          {fontRows}
          <Row label="Margin"><NumberInput label="Margin" unit="pt" min={0} max={300} value={margin} onChange={(margin) => put({ margin })} /></Row>
          <Row label="First Page Number"><NumberInput label="First Page Number" min={0} value={start} onChange={(v) => put({ start: Math.round(v) })} /></Row>
        </>
      )}
      {what === "watermark" && (
        <>
          {!image && <Row label="Text"><TextInput aria-label="Text" value={text} onChange={(e) => put({ text: e.target.value })} /></Row>}
          {imageRow}
          {image ? <Row label="Size"><NumberInput label="Image Size" unit="%" min={1} max={400} value={scale} onChange={(scale) => put({ scale })} /></Row> : fontRows}
          <Percent label="Opacity" value={opacity} onChange={(opacity) => put({ opacity })} />
          <Row label="Angle"><NumberInput label="Angle" unit="°" min={-360} max={360} step={15} value={angle} onChange={(angle) => put({ angle })} /></Row>
          <Row label="Position"><Choice label="Position" disabled={tile} value={position} onChange={(position) => put({ position })} options={POSITIONS} /></Row>
          <Check label="Repeat Across the Page" checked={tile} onChange={(tile) => put({ tile })} />
          <Check label="Place Behind the Page Content" checked={behind} onChange={(behind) => put({ behind })} />
        </>
      )}
      {what === "background" && (
        <>
          {!image && <Row label="Color"><ColorPicker label="Color" value={color} onChange={(color) => put({ color })} /></Row>}
          {imageRow}
          <Percent label="Opacity" value={opacity} onChange={(opacity) => put({ opacity })} />
        </>
      )}
      {what === "bates" && (
        <>
          <Row label="Prefix"><TextInput aria-label="Prefix" value={prefix} onChange={(e) => put({ prefix: e.target.value })} /></Row>
          <Row label="Suffix"><TextInput aria-label="Suffix" value={suffix} onChange={(e) => put({ suffix: e.target.value })} /></Row>
          <Row label="Digits"><NumberInput label="Digits" min={1} max={15} value={digits} onChange={(v) => put({ digits: Math.round(v) })} /></Row>
          <Row label="Start At"><NumberInput label="Start At" min={0} value={start} onChange={(v) => put({ start: Math.round(v) })} /></Row>
          <Row label="Position"><Choice label="Position" value={position} onChange={(position) => put({ position })} options={POSITIONS.filter(([p]) => /^[tb]/.test(p))} /></Row>
          {fontRows}
          <p className="text-muted-foreground text-xs tabular-nums">First Number: {prefix}{String(start).padStart(digits, "0")}{suffix}</p>
        </>
      )}
    </>
  )
  return { ...spec, ui, state, load: (saved?: Partial<DecorState>) => setState({ ...decorDefaults(what), ...saved }) }
}
export function DecorDialog({ tab, what }: { tab: Tab; what: Decor }) {
  const range = usePageRange(tab)
  const { title, ok, args, ui } = useDecor(what)
  return (
    <Modal title={title} width={what === "header_footer" ? 600 : 460} action="Add" disabled={!ok || !range.ok}
      onAction={async () => closeIf(await change(`decor.${what}`, { pages: range.pages, ...args }))}>
      {ui}
      {range.ui && <Labelled label="On">{range.ui}</Labelled>}
    </Modal>
  )
}

interface LabelRange { from: number; style: "decimal" | "roman" | "ROMAN" | "alpha" | "ALPHA" | "none"; prefix: string | null; start: number | null }
export function ContentsDialog({ tab }: { tab: Tab }) {
  const [title, setTitle] = useState("Contents")
  const [levels, setLevels] = useState(2)
  const [before, setBefore] = useState(1)
  return (
    <Modal title="Add a Contents Page" width={480} action="Add" onAction={async () => {
      const added = await change<number>("outline.contents", { title, levels, at: before - 1 })
      if (added === undefined) return
      close()
      goTo(before - 1)
    }}>
      <FieldDescription>Lists the bookmarks, or the headings if there are none, with links to their pages. It does not follow when you move pages later.</FieldDescription>
      <Row label="Title"><TextInput aria-label="Title" placeholder="None" value={title} onChange={(e) => setTitle(e.target.value)} /></Row>
      <Row label="Show"><Choice label="Show" value={levels} onChange={setLevels} options={[[1, "Main Headings Only"], [2, "Two Levels"], [3, "Three Levels"], [99, "All Levels"]]} /></Row>
      <Row label="Insert Before Page"><NumberInput label="Insert Before Page" min={1} max={tab.doc.page_count} value={before} onChange={(n) => setBefore(Math.round(n))} /></Row>
    </Modal>
  )
}

export function LabelsDialog({ tab }: { tab: Tab }) {
  const n = tab.doc.page_count
  const [parts, setParts] = useState<LabelRange[]>([{ from: 0, style: "decimal", prefix: null, start: 1 }])
  const [at, setAt] = useState(0)
  useEffect(() => void attempt(async () => {
    const found = await call<LabelRange[] | null>("page.label_ranges", { doc: tab.id })
    if (found?.length) setParts(found)
  }), [tab.id])
  const part = parts[at]
  const put = (patch: Partial<LabelRange>) => setParts(parts.map((p, i) => (i === at ? { ...p, ...patch } : p)))
  const free = [tab.view.page, parts[parts.length - 1].from + 1].find((p) => p > 0 && p < n && parts.every((o) => o.from !== p))
  const add = () => {
    const next = [...parts, { from: free!, style: "decimal", prefix: null, start: 1 } as LabelRange].sort((a, b) => a.from - b.from)
    setParts(next)
    setAt(next.findIndex((p) => p.from === free))
  }
  const remove = () => {
    setParts(parts.filter((_, i) => i !== at))
    setAt(at - 1)
  }
  const end = (i: number) => parts[i + 1]?.from ?? n
  return (
    <Modal title="Page Labels" note="Changes the page numbers shown in the viewer. The pages themselves stay as they are." action="Apply"
      onAction={async () => closeIf(await change("page.set_labels", { ranges: parts }))}>
      <Row label="Part">
        <Choice label="Part" className="flex-1" value={at} onChange={setAt} options={parts.map((p, i) => [i, end(i) - p.from > 1 ? `Pages ${p.from + 1} to ${end(i)}` : `Page ${p.from + 1}`] as const)} />
        <IconButton type="button" icon={Plus} label="Add a Part" disabled={free === undefined} onClick={add} />
        <IconButton type="button" icon={Trash2} label="Remove This Part" disabled={!at} onClick={remove} />
      </Row>
      <Row label="First Page"><NumberInput label="First Page" disabled={!at} min={at ? parts[at - 1].from + 2 : 1} max={end(at)} value={part.from + 1} onChange={(v) => put({ from: Math.round(v) - 1 })} /></Row>
      <Row label="Numbers"><Choice label="Numbers" value={part.style} onChange={(style) => put({ style })} options={[["decimal", "1, 2, 3"], ["roman", "i, ii, iii"], ["ROMAN", "I, II, III"], ["alpha", "a, b, c"], ["ALPHA", "A, B, C"], ["none", "None"]]} /></Row>
      <Row label="Prefix"><TextInput aria-label="Prefix" value={part.prefix ?? ""} onChange={(e) => put({ prefix: e.target.value || null })} /></Row>
      <Row label="Start At"><NumberInput label="Start At" min={1} value={part.start ?? 1} onChange={(v) => put({ start: Math.round(v) })} /></Row>
    </Modal>
  )
}

export function LinkDialog({ tab, page, rect, id }: { tab: Tab; page: number; rect: Rect; id?: string }) {
  const [kind, setKind] = useState<"url" | "page">("url")
  const [url, setUrl] = useState("https://")
  const [to, setTo] = useState(page + 1)
  useEffect(() => {
    if (id)
      void attempt(async () => {
        const t = (await call<Link[]>("link.list", { doc: tab.id, page })).find((l) => l.id === id)?.target
        if (t && "url" in t) setUrl(t.url)
        if (t && "page" in t) (setKind("page"), setTo(t.page + 1))
      })
  }, [id, page, tab.id])
  const ok = kind === "page" || /^(https?:\/\/.+|mailto:.+@.+)/i.test(url.trim())
  const target = kind === "url" ? { url: url.trim() } : { page: to - 1 }
  return (
    <Modal title={id ? "Edit Link" : "Add a Link"} action={id ? "Save" : "Add"} disabled={!ok} onAction={async () => closeIf(await (id ? change("link.update", { id, target }) : change("link.add", { page, rect, target })))}
      extra={id && <Button type="button" variant="outline" className="min-w-20" onClick={() => void change("link.delete", { ids: [id] }).then(closeIf)}>Remove</Button>}>
      <Row label="Goes To"><Choice label="Link Type" value={kind} onChange={setKind} options={[["url", "A Web or Email Address"], ["page", "A Page in This Document"]]} /></Row>
      {kind === "url" ? <Row label="Address"><TextInput aria-label="Address" autoFocus placeholder="https://" value={url} onChange={(e) => setUrl(e.target.value)} /></Row>
        : <Row label="Page"><NumberInput label="Page" min={1} max={tab.doc.page_count} value={to} onChange={(v) => setTo(Math.round(v))} /></Row>}
    </Modal>
  )
}
