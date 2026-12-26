import {
  Baseline, Droplets, FileDown, FileStack, Hash, ImagePlus, Images, Link2, ListChecks, ListTree, Lock, MousePointerClick, PaintBucket, PanelTop, ScanText, Scissors, SquareCheck,
  CircleDot, SquareDashed, SquarePen, Shrink, Signature, Stamp, TextCursorInput, Type, FileOutput, FileInput, Eraser, EyeOff, Grid2x2, Crop, Trash2, Upload, Download, RotateCcw, FileSearch, PenLine, ShieldCheck, type LucideIcon,
} from "lucide-react"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Check, Choice, EmptyNote, Row, Section, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { openDialog, runAction } from "@/lib/actions"
import { attempt, change, confirm, IMAGES, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { patchTab, set, useStore, type Tab } from "@/lib/store"
import type { NewAnnot, SearchHit } from "@/lib/types"
import { quadOf } from "@/lib/geometry"
import { plural } from "@/lib/utils"
import { imageAspect } from "@/tools/signatures"
import { runCompare, useCompare } from "@/tools/compare"
import { reveal } from "@/viewer/api"
import { useDocData } from "./document-parts"
import { ToolGrid } from "./markup-tools"
import { Opacity, StyleEditor } from "./style-editor"

/** Full-width command, icon in a fixed column. */
export function Command({ icon: Icon, children, onClick, disabled }: { icon: LucideIcon; children: React.ReactNode; onClick: () => unknown; disabled?: boolean }) {
  return (
    <Button variant="ghost" size="sm" disabled={disabled} className="-mx-1.5 justify-start gap-2.5 px-1.5 text-[13px] font-normal has-[>svg]:px-1.5" onClick={() => void onClick()}>
      <Icon className="text-muted-foreground" />{children}
    </Button>
  )
}
const act = (id: string) => () => runAction(id)

export function EditTools({ tab }: { tab: Tab }) {
  const decor = useDocData<string[]>(tab, "decor.list")
  const image = async () => {
    const [image_path] = await host.pickOpen({ title: "Choose an image", filters: IMAGES })
    if (image_path) set({ tool: "add-image", pending: { image_path, aspect: await imageAspect(image_path) } })
  }
  const NAMES: Record<string, string> = { header_footer: "Remove header and footer", watermark: "Remove watermark", background: "Remove background", bates: "Remove Bates numbers" }
  return (
    <>
      <Section title="Page content">
        <ToolGrid items={[["edit-content", "Edit", SquarePen], ["add-text", "Add text", Type], ["link", "Link", Link2], ["crop", "Crop", Crop]]} />
        <Command icon={ImagePlus} onClick={image}>Add an image</Command>
      </Section>
      <StyleEditor tab={tab} />
      <Section title="On every page">
        <div className="grid">
          <Command icon={PanelTop} onClick={act("doc.header_footer")}>Header and footer</Command>
          <Command icon={Stamp} onClick={act("doc.watermark")}>Watermark</Command>
          <Command icon={PaintBucket} onClick={act("doc.background")}>Background</Command>
          <Command icon={Hash} onClick={act("doc.bates")}>Bates numbering</Command>
          {decor?.map((k) => <Command key={k} icon={Trash2} onClick={() => change("decor.remove", { kind: k })}>{NAMES[k] ?? k}</Command>)}
        </div>
      </Section>
      <Section title="Scans"><Command icon={ScanText} onClick={act("doc.ocr")}>Recognize text (OCR)</Command></Section>
    </>
  )
}

export function PagesTools() {
  return (
    <>
      <Section title="Add">
        <div className="grid">
          <Command icon={FileInput} onClick={act("doc.insert")}>Insert pages</Command>
          <Command icon={FileStack} onClick={act("file.merge")}>Combine files</Command>
        </div>
      </Section>
      <Section title="Take out">
        <div className="grid">
          <Command icon={FileOutput} onClick={act("doc.extract")}>Extract pages</Command>
          <Command icon={Scissors} onClick={act("doc.extract")}>Split document</Command>
        </div>
      </Section>
      <Section title="Number"><Command icon={Hash} onClick={act("doc.labels")}>Page labels</Command></Section>
      <Section><p className="text-muted-foreground text-xs text-pretty">Click to select pages, Shift-click for a range, Ctrl-click for several. Drag to reorder.</p></Section>
    </>
  )
}

export function FormTools({ tab }: { tab: Tab }) {
  const highlight = useStore((s) => s.prefs.highlight_fields)
  const base = tab.doc.name.replace(/\.pdf$/i, "")
  const exportAs = async (format: string) => {
    const path = await host.pickSave({ title: "Export form data", name: `${base}.${format}`, filters: [{ name: format.toUpperCase(), extensions: [format] }] })
    if (path && (await attempt(async () => (await call("form.export", { doc: tab.id, path, format }), true)))) toast.success("Form data exported")
  }
  const list = tab.fields ?? []
  return (
    <>
      <Section title="Add a field">
        <ToolGrid items={[
          ["field-text", "Text", TextCursorInput], ["field-checkbox", "Check", SquareCheck], ["field-radio", "Radio", CircleDot], ["field-combo", "Dropdown", ListTree],
          ["field-list", "List", ListChecks], ["field-button", "Button", MousePointerClick], ["field-signature", "Signature", Signature],
        ]} />
      </Section>
      <Section title={list.length ? plural(list.length, "field") : "Fields"}>
        {!list.length && <p className="text-muted-foreground text-xs">Pick a field type and drag on the page.</p>}
        <ul className="-mx-1.5 grid max-h-72 overflow-y-auto">
          {list.map((f) => (
            <li key={f.id}>
              <button className="hover:bg-accent flex h-7 w-full items-center gap-2 rounded-md px-1.5 text-left text-[13px]"
                onClick={() => (patchTab(tab.id, { selected: [`field:${f.id}`] }), reveal(f.page, f.rect))} onDoubleClick={() => openDialog({ kind: "field", id: f.id })}>
                <span className="flex-1 truncate">{f.name}</span><span className="text-muted-foreground text-xs">{f.kind}</span>
              </button>
            </li>
          ))}
        </ul>
      </Section>
      <Section title="Data">
        <div className="grid">
          <Command icon={Upload} onClick={async () => {
            const [path] = await host.pickOpen({ title: "Import form data", filters: [{ name: "Form data", extensions: ["fdf", "xfdf", "csv", "json"] }] })
            if (path) {
              const n = await change<number>("form.import", { path })
              if (n != null) toast.success(`${plural(n, "field")} filled in`)
            }
          }}>Import data</Command>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="sm" disabled={!list.length} className="-mx-1.5 justify-start gap-2.5 px-1.5 text-[13px] font-normal has-[>svg]:px-1.5"><Download className="text-muted-foreground" />Export data</Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start">{["fdf", "xfdf", "csv", "json", "txt"].map((f) => <DropdownMenuItem key={f} onSelect={() => void exportAs(f)}>{f.toUpperCase()}</DropdownMenuItem>)}</DropdownMenuContent>
          </DropdownMenu>
          <Command icon={RotateCcw} disabled={!list.length} onClick={() => change("form.reset")}>Clear form</Command>
          <Command icon={FileDown} disabled={!list.length} onClick={async () => {
            if (await confirm("Flatten the form?", "Fields become plain page content and can no longer be filled in.", "Flatten")) await change("form.flatten")
          }}>Flatten form</Command>
        </div>
        <Check label="Highlight fields" checked={highlight} onChange={(highlight_fields) => setPrefs({ highlight_fields })} />
      </Section>
    </>
  )
}

export function RedactTools({ tab }: { tab: Tab }) {
  const [patterns, setPatterns] = useState<{ id: string; label: string }[]>([])
  const [on, setOn] = useState<string[]>([])
  const [custom, setCustom] = useState("")
  const [found, setFound] = useState<number | null>(null)
  const strength = useStore((s) => s.prefs.styles.blur?.opacity ?? 0.5)
  useEffect(() => void attempt(async () => setPatterns(await call("redact.patterns"))), [])
  const marks = tab.annots?.filter((a) => a.kind === "redact").length ?? 0
  const search = async () => {
    const hits = await attempt(() => call<SearchHit[]>("redact.find", { doc: tab.id, patterns: on, custom: custom.split(",").map((s) => s.trim()).filter(Boolean) }))
    if (!hits) return
    setFound(hits.length)
    const annots: NewAnnot[] = hits.filter((h) => h.rects.length).map((h) => ({ page: h.page, kind: "redact", quads: h.rects.map((r) => quadOf(r, tab.geometry[h.page].rotate)), color: "#dc2626", fill: "#000000" }))
    if (annots.length) await change("annot.add", { annots })
  }
  const apply = async () => {
    if (!(await confirm(`Apply ${plural(marks, "redaction")}?`, "Everything under the marks is permanently removed from the file, not just covered. Save under a new name if you need to keep the original." + (tab.fields?.some((f) => f.signed) ? " The signatures in this document are cleared, because the signed content changes." : ""), "Apply redactions", true))) return
    const r = await change<{ regions: number }>("redact.apply")
    if (r) toast.success("Redactions applied", { description: "Hidden information such as metadata may remain.", action: { label: "Check now", onClick: () => openDialog({ kind: "sanitize" }) } })
  }
  return (
    <>
      <Section title="Redact">
        <ToolGrid items={[["redact", "Mark", SquareDashed], ["blackout", "Black out", PaintBucket], ["whiteout", "White out", Eraser]]} />
        <Button size="sm" disabled={!marks} onClick={() => void apply()}>{marks ? `Apply ${plural(marks, "redaction")}` : "Nothing marked"}</Button>
      </Section>
      <Section title="Blur and pixelate">
        <ToolGrid items={[["blur", "Blur", Droplets], ["pixelate", "Pixelate", Grid2x2]]} />
        <Opacity label="Strength" value={strength} onChange={(opacity) => setPrefs({ styles: { ...useStore.getState().prefs.styles, blur: { opacity } } })} />
        <p className="text-muted-foreground text-xs text-pretty">The original content is removed, but blurred text can sometimes be guessed. Use redaction for secrets.</p>
      </Section>
      <Section title="Find and mark">
        <div className="grid gap-2">{patterns.map((p) => <Check key={p.id} label={p.label} checked={on.includes(p.id)} onChange={(v) => setOn(v ? [...on, p.id] : on.filter((x) => x !== p.id))} />)}</div>
        <TextInput placeholder="Words, separated by commas" aria-label="Words to find" value={custom} onChange={(e) => setCustom(e.target.value)} />
        <Button variant="outline" size="sm" disabled={!on.length && !custom.trim()} onClick={() => void search()}><FileSearch />Mark matches</Button>
        {found != null && <p className="text-muted-foreground text-xs">{found ? `${plural(found, "match", "matches")} marked. Review them, then apply.` : "No matches found."}</p>}
      </Section>
      <Section title="Hidden information"><Command icon={EyeOff} onClick={act("doc.sanitize")}>Find and remove</Command></Section>
    </>
  )
}

export function ProtectTools({ tab }: { tab: Tab }) {
  return (
    <>
      <Section title="Password">
        <p className="text-muted-foreground text-xs text-pretty">{tab.doc.security ? "This document is protected with a password." : "Anyone can open and change this document."}</p>
        <Button variant="outline" size="sm" onClick={act("doc.protect")}><Lock />{tab.doc.security ? "Change protection" : "Protect with a password"}</Button>
      </Section>
      <Section title="Certificate signature">
        <p className="text-muted-foreground text-xs text-pretty">Proves who signed and shows if anything changed afterwards.</p>
        <div className="grid">
          <Command icon={PenLine} onClick={() => set({ tool: "signature-field" })}>Draw a signature box</Command>
          <Command icon={Signature} onClick={act("doc.sign")}>Sign without a visible box</Command>
          <Command icon={ShieldCheck} onClick={() => openDialog({ kind: "sign", certify: true })}>Certify the document</Command>
          <Command icon={ListChecks} onClick={() => setPrefs({ left: "signatures" })}>Check signatures</Command>
        </div>
      </Section>
      <Section title="Privacy">
        <div className="grid">
          <Command icon={EyeOff} onClick={act("doc.sanitize")}>Remove hidden information</Command>
          <Command icon={FileDown} onClick={act("doc.flatten")}>Flatten comments and fields</Command>
        </div>
      </Section>
    </>
  )
}

export function ExportTools({ tab }: { tab: Tab }) {
  const as = (format: string) => () => openDialog({ kind: "export", format })
  return (
    <>
      <Section title="Images"><div className="grid">
        <Command icon={Images} onClick={as("png")}>Pages as images</Command>
        <Command icon={ImagePlus} onClick={async () => {
          const dir = await host.pickFolder("Save pictures to")
          const { runJob } = await import("@/lib/docs")
          const files = dir && (await runJob<string[]>("Extracting pictures", "export.extract_images", { doc: tab.id, dir }))
          if (files) toast.success(files.length ? `${plural(files.length, "picture")} saved` : "There are no pictures in this document.")
        }}>Pictures inside the document</Command>
      </div></Section>
      <Section title="Documents"><div className="grid">
        <Command icon={FileOutput} onClick={as("docx")}>Word document</Command>
        <Command icon={Baseline} onClick={as("txt")}>Text, HTML, Markdown, CSV</Command>
      </div></Section>
      <Section title="PDF"><div className="grid">
        <Command icon={ShieldCheck} onClick={as("pdfa2b")}>PDF/A for archiving</Command>
        <Command icon={Images} onClick={as("pdf_image")}>PDF made of page images</Command>
        <Command icon={Shrink} onClick={act("file.optimize")}>Reduce file size</Command>
      </div></Section>
    </>
  )
}

export function ComparePanel({ tab }: { tab: Tab }) {
  const tabs = useStore((s) => s.tabs)
  const others = tabs.filter((t) => t.id !== tab.id)
  const [other, setOther] = useState<number>(others[0]?.id ?? 0)
  const [mode, setMode] = useState<"text" | "visual">("text")
  const result = useCompare()
  if (!others.length) return <EmptyNote>Open the other version in a second tab, then come back here.</EmptyNote>
  const target = others.some((o) => o.id === other) ? other : others[0].id
  const s = result?.data.summary
  return (
    <>
      <Section title="Compare this document">
        <Row label="With older"><Choice label="Older version" value={target} onChange={setOther} options={others.map((o) => [o.id, o.doc.name] as const)} /></Row>
        <Row label="Look at"><Choice label="Compare by" value={mode} onChange={setMode} options={[["text", "Text"], ["visual", "Appearance"]]} /></Row>
        <Button size="sm" onClick={() => void runCompare(target, tab.id, mode)}>Compare</Button>
      </Section>
      {s && (
        <Section title="Result">
          {([["Added", s.added], ["Removed", s.removed], ["Changed", s.changed], ["Pages added", s.pages_added], ["Pages removed", s.pages_removed]] as const).map(([l, n]) => (
            <div key={l} className="flex justify-between text-[13px]"><span className="text-muted-foreground">{l}</span><span className="tabular-nums">{n}</span></div>
          ))}
        </Section>
      )}
    </>
  )
}
