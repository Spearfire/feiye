import { ScrollArea } from "@/components/ui/scroll-area"
import {
  Accessibility, Replace, Scaling, Archive, Clock, FileImage, FileLock, FileText, Globe, LockOpen, Table, Baseline, Droplets, FileDown, FileStack, Hash, ImagePlus, Images, Link2, ListChecks, ListTree, Lock, MousePointerClick, PaintBucket, PanelTop, ScanText, Scissors, SquareCheck,
  CircleDot, SquareDashed, SquarePen, Shrink, Signature, Stamp, TextCursorInput, Type, FileOutput, FileInput, Eraser, EyeOff, Grid2x2, Crop, Trash2, Upload, Download, RotateCcw, FileSearch, PenLine, ShieldCheck, type LucideIcon,
} from "lucide-react"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Check, Choice, EmptyNote, Row, Section, TextInput } from "@/components/parts"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { openDialog, runAction } from "@/lib/actions"
import { attempt, change, confirm, IMAGES, runJob, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { patchTab, set, useStore, type Tab } from "@/lib/store"
import type { NewAnnot, Rect, SearchHit } from "@/lib/types"
import { quadOf } from "@/lib/geometry"
import { plural, stem } from "@/lib/utils"
import { imageAspect } from "@/tools/signatures"
import { runCompare, useCompare } from "@/tools/compare"
import { reveal } from "@/viewer/api"
import { removeProtection } from "@/dialogs/security-dialogs"
import { useDocData } from "./document-parts"
import { ToolGrid } from "./markup-tools"
import { Opacity, StyleEditor } from "./style-editor"

/** Full-width command, icon in a fixed column. */
export function Command({ icon: Icon, children, onClick, disabled }: { icon: LucideIcon; children: React.ReactNode; onClick: () => unknown; disabled?: boolean }) {
  return (
    <Button variant="ghost" disabled={disabled} className="-mx-2 justify-start gap-2 font-normal" onClick={() => void onClick()}>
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
      <Section title="Scans and accessibility">
        <div className="grid">
          <Command icon={ScanText} onClick={act("doc.ocr")}>Recognize text (OCR)</Command>
          <Command icon={Accessibility} onClick={act("doc.access")}>Tags and descriptions</Command>
        </div>
      </Section>
    </>
  )
}

export function PagesTools() {
  return (
    <>
      <Section title="Add">
        <div className="grid">
          <Command icon={FileInput} onClick={act("doc.insert")}>Insert pages</Command>
          <Command icon={Replace} onClick={act("doc.replace")}>Replace pages</Command>
          <Command icon={FileStack} onClick={act("file.merge")}>Merge PDFs and Files</Command>
        </div>
      </Section>
      <Section title="Shape">
        <div className="grid">
          <Command icon={Crop} onClick={act("doc.crop")}>Crop pages</Command>
          <Command icon={Scaling} onClick={act("doc.resize")}>Change page size</Command>
        </div>
      </Section>
      <Section title="Take out">
        <div className="grid">
          <Command icon={FileOutput} onClick={act("doc.extract")}>Extract pages</Command>
          <Command icon={Scissors} onClick={act("doc.split")}>Split document</Command>
        </div>
      </Section>
      <Section title="Number"><Command icon={Hash} onClick={act("doc.labels")}>Page labels</Command></Section>
      <Section><FieldDescription>Click to select pages, Shift-click for a range, Ctrl-click for several. Drag to reorder.</FieldDescription></Section>
    </>
  )
}

export function FormTools({ tab }: { tab: Tab }) {
  const highlight = useStore((s) => s.prefs.highlight_fields)
  const base = stem(tab.doc.name)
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
        {!list.length && <FieldDescription>Pick a field type and drag on the page.</FieldDescription>}
        <ScrollArea className="-mx-2 max-h-72"><ul className="grid">
          {list.map((f) => (
            <li key={f.id}>
              <Button variant="ghost" className="w-full justify-start font-normal"
                onClick={() => (patchTab(tab.id, { selected: [`field:${f.id}`] }), reveal(f.page, f.rect))} onDoubleClick={() => openDialog({ kind: "field", id: f.id })}>
                <span className="min-w-0 flex-1 truncate text-left">{f.name}</span><Badge variant="outline">{f.kind}</Badge>
              </Button>
            </li>
          ))}
        </ul></ScrollArea>
      </Section>
      <Section title="Data">
        <div className="grid">
          <Command icon={Download} onClick={async () => {
            const [path] = await host.pickOpen({ title: "Import form data", filters: [{ name: "Form data", extensions: ["fdf", "xfdf", "csv", "json"] }] })
            if (path) {
              const n = await change<number>("form.import", { path })
              if (n != null) toast.success(`${plural(n, "field")} filled in`)
            }
          }}>Import data</Command>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" disabled={!list.length} className="-mx-2 justify-start gap-2 font-normal"><Upload className="text-muted-foreground" />Export data</Button>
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
    // Searching again must not mark the same words twice.
    const marked = tab.annots?.filter((a) => a.kind === "redact") ?? []
    const covered = (page: number, [x0, y0, x1, y1]: Rect) =>
      marked.some((a) => a.page === page && a.rect[0] <= (x0 + x1) / 2 && a.rect[2] >= (x0 + x1) / 2 && a.rect[1] <= (y0 + y1) / 2 && a.rect[3] >= (y0 + y1) / 2)
    const annots: NewAnnot[] = hits.filter((h) => h.rects.length && !h.rects.every((r) => covered(h.page, r))).map((h) => ({ page: h.page, kind: "redact", quads: h.rects.map((r) => quadOf(r, tab.geometry[h.page].rotate)), color: "#dc2626", fill: "#000000" }))
    if (annots.length) await change("annot.add", { annots })
    setFound(hits.length)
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
        <Button disabled={!marks} onClick={() => void apply()}>{marks ? `Apply ${plural(marks, "redaction")}` : "Nothing marked"}</Button>
      </Section>
      <Section title="Blur and pixelate">
        <ToolGrid items={[["blur", "Blur", Droplets], ["pixelate", "Pixelate", Grid2x2]]} />
        <Opacity label="Strength" value={strength} onChange={(opacity) => setPrefs({ styles: { ...useStore.getState().prefs.styles, blur: { opacity } } })} />
        <FieldDescription>The original content is removed, but blurred text can sometimes be guessed. Use redaction for secrets.</FieldDescription>
      </Section>
      <Section title="Find and mark">
        <div className="grid gap-2">{patterns.map((p) => <Check key={p.id} label={p.label} checked={on.includes(p.id)} onChange={(v) => setOn(v ? [...on, p.id] : on.filter((x) => x !== p.id))} />)}</div>
        <TextInput placeholder="Words, separated by commas" aria-label="Words to find" value={custom} onChange={(e) => setCustom(e.target.value)} />
        <Button variant="outline" disabled={!on.length && !custom.trim()} onClick={() => void search()}><FileSearch />Mark matches</Button>
        {found != null && <FieldDescription>{found ? `${plural(found, "match", "matches")} marked. Review them, then apply.` : "No matches found."}</FieldDescription>}
      </Section>
      <Section title="Hidden information"><Command icon={EyeOff} onClick={act("doc.sanitize")}>Find and remove</Command></Section>
    </>
  )
}

const CIPHERS: Record<string, string> = { aes256: "AES-256", aes128: "AES-128", rc4_128: "RC4, 128-bit (outdated)", rc4_40: "RC4, 40-bit (outdated)" }
export function ProtectTools({ tab }: { tab: Tab }) {
  const now = useDocData<{ protected: boolean; has_open_password: boolean; has_owner_password: boolean; algorithm: string | null; pending: boolean }>(tab, "security.get")
  const fact = (label: string, value: string) => <Row label={label}><span className="w-full text-right text-xs/relaxed">{value}</span></Row>
  return (
    <>
      <Section title="This document">
        {fact("Encryption", now?.protected ? (CIPHERS[now.algorithm ?? ""] ?? "Yes") : "None")}
        {fact("Opens", now?.has_open_password ? "With a password" : "For anyone")}
        {fact("Limits", now?.has_owner_password ? "Set by the author" : "None")}
        {now?.pending && <FieldDescription>Takes effect when you save.</FieldDescription>}
      </Section>
      <Section title="Encryption">
        <div className="grid">
          <Command icon={Lock} onClick={act("doc.protect")}>{now?.protected ? "Change password or limits" : "Protect with a password"}</Command>
          {now?.protected && <Command icon={LockOpen} onClick={() => void removeProtection()}>Remove protection</Command>}
          <Command icon={FileLock} onClick={act("doc.export_protected")}>Export a protected copy</Command>
        </div>
      </Section>
      <Section title="Signatures">
        <div className="grid">
          <Command icon={TextCursorInput} onClick={act("doc.signature_field")}>Add a signature field</Command>
          <Command icon={PenLine} onClick={() => set({ tool: "signature-field" })}>Sign in a box you draw</Command>
          <Command icon={Signature} onClick={act("doc.sign")}>Sign invisibly</Command>
          <Command icon={ShieldCheck} onClick={() => openDialog({ kind: "sign", certify: true })}>Certify and limit changes</Command>
          <Command icon={Clock} onClick={act("doc.timestamp")}>Add a timestamp</Command>
          <Command icon={ListChecks} onClick={() => setPrefs({ left: "signatures" })}>Check signatures</Command>
        </div>
      </Section>
      <Section title="Privacy">
        <div className="grid">
          <Command icon={SquareDashed} onClick={() => setPrefs({ right: "redact" })}>Redact content</Command>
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
      <Section title="PDF"><div className="grid">
        <Command icon={FileText} onClick={as("pdf")}>PDF</Command>
        <Command icon={FileLock} onClick={act("doc.export_protected")}>Protected PDF</Command>
        <Command icon={Archive} onClick={as("pdfa2b")}>PDF/A for archiving</Command>
        <Command icon={Images} onClick={as("pdf_image")}>PDF with pages as images</Command>
        <Command icon={Shrink} onClick={act("file.optimize")}>Reduce this file's size</Command>
      </div></Section>
      <Section title="Documents"><div className="grid">
        <Command icon={FileOutput} onClick={as("docx")}>Word</Command>
        <Command icon={Type} onClick={as("rtf")}>Rich text</Command>
        <Command icon={Globe} onClick={as("html")}>Web page</Command>
        <Command icon={Hash} onClick={as("md")}>Markdown</Command>
        <Command icon={Baseline} onClick={as("txt")}>Plain text</Command>
        <Command icon={Table} onClick={as("csv")}>Tables as CSV</Command>
      </div></Section>
      <Section title="Images"><div className="grid">
        <Command icon={FileImage} onClick={as("png")}>Pages as images</Command>
        <Command icon={PenLine} onClick={as("svg")}>Pages as SVG</Command>
        <Command icon={ImagePlus} onClick={async () => {
          const dir = await host.pickFolder("Save pictures to")
          const files = dir && (await runJob<string[]>("Extracting pictures", "export.extract_images", { doc: tab.id, dir }))
          if (files) toast.success(files.length ? `${plural(files.length, "picture")} saved` : "There are no pictures in this document.")
        }}>Pictures inside the document</Command>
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
  // The last result may belong to another document.
  const s = result?.b === tab.id && result.a === target ? result.data.summary : undefined
  return (
    <>
      <Section title="Compare this document">
        <Row label="With older"><Choice label="Older version" value={target} onChange={setOther} options={others.map((o) => [o.id, o.doc.name] as const)} /></Row>
        <Row label="Look at"><Choice label="Compare by" value={mode} onChange={setMode} options={[["text", "Text"], ["visual", "Appearance"]]} /></Row>
        <Button onClick={() => void runCompare(target, tab.id, mode)}>Compare</Button>
      </Section>
      {s && (
        <Section title="Result">
          {([["Added", s.added], ["Removed", s.removed], ["Changed", s.changed], ["Pages added", s.pages_added], ["Pages removed", s.pages_removed]] as const).map(([l, n]) => (
            <div key={l} className="flex justify-between text-xs/relaxed"><span className="text-muted-foreground">{l}</span><span className="tabular-nums">{n}</span></div>
          ))}
        </Section>
      )}
    </>
  )
}
