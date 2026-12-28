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
import { byId, isEnabled, openDialog, runAction } from "@/lib/actions"
import { attempt, change, confirm, IMAGES, runJob, setPrefs, work } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { patchTab, set, useStore, type Tab } from "@/lib/store"
import type { SearchHit } from "@/lib/types"
import { plural, stem } from "@/lib/utils"
import { imageAspect } from "@/tools/signatures"
import { runCompare, useCompare } from "@/tools/compare"
import { reveal } from "@/viewer/api"
import { removeProtection } from "@/dialogs/security-dialogs"
import { useDocData } from "./document-parts"
import { ToolGrid } from "./markup-tools"
import { markMatches, Matches, type Match } from "./matches"
import { Opacity, StyleEditor } from "./style-editor"

/** Full-width command, icon in a fixed column. */
function Command({ icon: Icon, children, onClick, id, disabled }: { icon: LucideIcon; children: React.ReactNode; onClick?: () => unknown; /** An entry of the action table, which knows whether there is anything to do. */ id?: string; disabled?: boolean }) {
  useStore((s) => s.prefs.lockdown)
  return (
    <Button variant="ghost" disabled={disabled || (!!id && !isEnabled(byId[id]))} className="-mx-2 justify-start gap-2 font-normal" onClick={() => void (id ? runAction(id) : onClick?.())}>
      <Icon className="text-muted-foreground" />{children}
    </Button>
  )
}
export function EditTools({ tab }: { tab: Tab }) {
  const decor = useDocData<string[]>(tab, "decor.list")
  const image = async () => {
    const [image_path] = await host.pickOpen({ title: "Choose an Image", filters: IMAGES })
    if (image_path) set({ tool: "add-image", pending: { image_path, aspect: await imageAspect(image_path) } })
  }
  const NAMES: Record<string, string> = { header_footer: "Remove Header and Footer", watermark: "Remove Watermark", background: "Remove Background", bates: "Remove Bates Numbers" }
  return (
    <>
      <Section title="Page Content">
        <ToolGrid items={[["edit-content", "Edit", SquarePen], ["add-text", "Add Text", Type], ["link", "Link", Link2], ["crop", "Crop", Crop]]} />
        <Command icon={ImagePlus} onClick={image}>Add an Image</Command>
      </Section>
      <StyleEditor tab={tab} />
      <Section title="On Every Page">
        <div className="grid">
          <Command icon={PanelTop} id="doc.header_footer">Header and Footer</Command>
          <Command icon={Stamp} id="doc.watermark">Watermark</Command>
          <Command icon={PaintBucket} id="doc.background">Background</Command>
          <Command icon={Hash} id="doc.bates">Bates Numbering</Command>
          {decor?.map((k) => <Command key={k} icon={Trash2} onClick={() => change("decor.remove", { kind: k })}>{NAMES[k] ?? k}</Command>)}
        </div>
      </Section>
      <Section title="Scans and Accessibility">
        <div className="grid">
          <Command icon={ScanText} id="doc.ocr">Recognize Text (OCR)</Command>
          <Command icon={Accessibility} id="doc.access">Tags and Descriptions</Command>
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
          <Command icon={FileInput} id="doc.insert">Insert Pages</Command>
          <Command icon={Replace} id="doc.replace">Replace Pages</Command>
          <Command icon={FileStack} id="file.merge">Merge PDFs and Files</Command>
        </div>
      </Section>
      <Section title="Shape">
        <div className="grid">
          <Command icon={Crop} id="doc.crop">Crop Pages</Command>
          <Command icon={Scaling} id="doc.resize">Change Page Size</Command>
        </div>
      </Section>
      <Section title="Take Out">
        <div className="grid">
          <Command icon={FileOutput} id="doc.extract">Extract Pages</Command>
          <Command icon={Scissors} id="doc.split">Split Document</Command>
        </div>
      </Section>
      <Section title="Number"><Command icon={Hash} id="doc.labels">Page Labels</Command></Section>
      <Section><FieldDescription>Click to select pages, Shift-click for a range, Ctrl-click for several. Drag to reorder.</FieldDescription></Section>
    </>
  )
}

export function FormTools({ tab }: { tab: Tab }) {
  const highlight = useStore((s) => s.prefs.highlight_fields)
  const base = stem(tab.doc.name)
  const exportAs = async (format: string) => {
    const path = await host.pickSave({ title: "Export Form Data", name: `${base}.${format}`, filters: [{ name: format.toUpperCase(), extensions: [format] }] })
    if (path && (await attempt(async () => (await call("form.export", { doc: tab.id, path, format }), true)))) toast.success("Form data exported")
  }
  const list = tab.fields ?? []
  return (
    <>
      <Section title="Add a Field">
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
            const [path] = await host.pickOpen({ title: "Import Form Data", filters: [{ name: "Form Data", extensions: ["fdf", "xfdf", "csv", "json"] }] })
            if (path) {
              const n = await change<number>("form.import", { path })
              if (n != null) toast.success(`${plural(n, "field")} filled in`)
            }
          }}>Import Data</Command>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" disabled={!list.length} className="-mx-2 justify-start gap-2 font-normal"><Upload className="text-muted-foreground" />Export Data</Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start">{["fdf", "xfdf", "csv", "json", "txt"].map((f) => <DropdownMenuItem key={f} onSelect={() => void exportAs(f)}>{f.toUpperCase()}</DropdownMenuItem>)}</DropdownMenuContent>
          </DropdownMenu>
          <Command icon={RotateCcw} disabled={!list.length} onClick={() => change("form.reset")}>Clear Form</Command>
          <Command icon={FileDown} disabled={!list.length} onClick={async () => {
            if (await confirm("Flatten the Form?", "Fields become plain page content and can no longer be filled in.", "Flatten")) await change("form.flatten")
          }}>Flatten Form</Command>
        </div>
        <Check label="Highlight Fields" checked={highlight} onChange={(highlight_fields) => setPrefs({ highlight_fields })} />
      </Section>
    </>
  )
}

export function RedactTools({ tab }: { tab: Tab }) {
  const [patterns, setPatterns] = useState<{ id: string; label: string }[]>([])
  const [on, setOn] = useState<string[]>([])
  const [custom, setCustom] = useState("")
  const [found, setFound] = useState<Match[] | null>(null)
  const strength = useStore((s) => s.prefs.styles.blur?.opacity ?? 0.5)
  useEffect(() => void attempt(async () => setPatterns(await call("redact.patterns"))), [])
  const marks = tab.annots?.filter((a) => a.kind === "redact").length ?? 0
  const search = async () => {
    const hits = await attempt(() => work<SearchHit[]>("redact.find", { doc: tab.id, patterns: on, custom: custom.split(",").map((s) => s.trim()).filter(Boolean) }))
    if (hits) setFound(await markMatches(tab, hits))
  }
  const apply = async () => {
    if (!(await confirm(`Apply ${plural(marks, "Redaction")}?`, "Everything under the marks is permanently removed from the file, not just covered. Save under a new name if you need to keep the original." + (tab.fields?.some((f) => f.signed) ? " The signatures in this document are cleared, because the signed content changes." : ""), "Apply Redactions", true))) return
    const r = await change<{ regions: number }>("redact.apply")
    if (!r) return
    // What was found is gone.
    setFound(null)
    toast.success("Redactions applied", { description: "Hidden information such as metadata may remain.", action: { label: "Check Now", onClick: () => openDialog({ kind: "sanitize" }) } })
  }
  return (
    <>
      <Section title="Redact">
        <ToolGrid items={[["redact", "Mark", SquareDashed], ["blackout", "Black Out", PaintBucket], ["whiteout", "White Out", Eraser]]} />
        <Button disabled={!marks} onClick={() => void apply()}>{marks ? `Apply ${plural(marks, "Redaction")}` : "Apply Redactions"}</Button>
        <FieldDescription>Mark only outlines an area, so you can look it over before you apply. Black Out and White Out remove what is underneath right away.</FieldDescription>
      </Section>
      <Section title="Find and Mark">
        <div className="grid gap-2">{patterns.map((p) => <Check key={p.id} label={p.label} checked={on.includes(p.id)} onChange={(v) => setOn(v ? [...on, p.id] : on.filter((x) => x !== p.id))} />)}</div>
        <TextInput placeholder="Words, separated by commas" aria-label="Words to Find" value={custom} onChange={(e) => setCustom(e.target.value)} />
        <Button variant="outline" disabled={!on.length && !custom.trim()} onClick={() => void search()}><FileSearch />Mark Matches</Button>
        {found && <Matches tab={tab} list={found} onChange={setFound} />}
      </Section>
      <Section title="Blur and Pixelate">
        <ToolGrid items={[["blur", "Blur", Droplets], ["pixelate", "Pixelate", Grid2x2]]} />
        <Opacity label="Strength" value={strength} onChange={(opacity) => setPrefs({ styles: { ...useStore.getState().prefs.styles, blur: { opacity } } })} />
        <FieldDescription>The original content is removed, but blurred text can sometimes be guessed. Use redaction for secrets.</FieldDescription>
      </Section>
      <Section title="Hidden Information"><Command icon={EyeOff} id="doc.sanitize">Find and Remove</Command></Section>
    </>
  )
}

const CIPHERS: Record<string, string> = { aes256: "AES-256", aes128: "AES-128", rc4_128: "RC4, 128-bit (Outdated)", rc4_40: "RC4, 40-bit (Outdated)" }
export function ProtectTools({ tab }: { tab: Tab }) {
  const now = useDocData<{ protected: boolean; has_open_password: boolean; has_owner_password: boolean; algorithm: string | null; pending: boolean }>(tab, "security.get")
  const fact = (label: string, value: string) => <Row label={label}><span className="w-full text-right text-xs/relaxed">{value}</span></Row>
  return (
    <>
      <Section title="This Document">
        {fact("Encryption", now?.protected ? (CIPHERS[now.algorithm ?? ""] ?? "Yes") : "None")}
        {fact("Opens", now?.has_open_password ? "With a Password" : "For Anyone")}
        {fact("Limits", now?.has_owner_password ? "Set by the Author" : "None")}
        {now?.pending && <FieldDescription>Takes effect when you save.</FieldDescription>}
      </Section>
      <Section title="Encryption">
        <div className="grid">
          <Command icon={Lock} id="doc.protect">{now?.protected ? "Change Password or Limits" : "Protect with a Password"}</Command>
          {now?.protected && <Command icon={LockOpen} onClick={() => void removeProtection()}>Remove Protection</Command>}
          <Command icon={FileLock} id="doc.export_protected">Export a Protected Copy</Command>
        </div>
      </Section>
      <Section title="Signatures">
        <div className="grid">
          <Command icon={TextCursorInput} id="doc.signature_field">Add a Signature Field</Command>
          <Command icon={PenLine} onClick={() => set({ tool: "signature-field" })}>Sign in a Box You Draw</Command>
          <Command icon={Signature} id="doc.sign">Sign Invisibly</Command>
          <Command icon={ShieldCheck} onClick={() => openDialog({ kind: "sign", certify: true })}>Certify and Limit Changes</Command>
          <Command icon={Clock} id="doc.timestamp">Add a Timestamp</Command>
          <Command icon={ListChecks} disabled={tab.facts?.signed === false} onClick={() => setPrefs({ left: "signatures" })}>Check Signatures</Command>
        </div>
      </Section>
      <Section title="Privacy">
        <div className="grid">
          <Command icon={SquareDashed} onClick={() => setPrefs({ right: "redact" })}>Redact Content</Command>
          <Command icon={EyeOff} id="doc.sanitize">Remove Hidden Information</Command>
          <Command icon={FileDown} id="doc.flatten">Flatten Comments and Fields</Command>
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
        <Command icon={FileLock} id="doc.export_protected">Protected PDF</Command>
        <Command icon={Archive} onClick={as("pdfa2b")}>PDF/A for Archiving</Command>
        <Command icon={Images} onClick={as("pdf_image")}>PDF with Pages as Images</Command>
        <Command icon={Shrink} id="file.optimize">Reduce This File's Size</Command>
      </div></Section>
      <Section title="Documents"><div className="grid">
        <Command icon={FileOutput} onClick={as("docx")}>Word</Command>
        <Command icon={Type} onClick={as("rtf")}>Rich Text</Command>
        <Command icon={Globe} onClick={as("html")}>Web Page</Command>
        <Command icon={Hash} onClick={as("md")}>Markdown</Command>
        <Command icon={Baseline} onClick={as("txt")}>Plain Text</Command>
        <Command icon={Table} onClick={as("csv")}>Tables as CSV</Command>
      </div></Section>
      <Section title="Images"><div className="grid">
        <Command icon={FileImage} onClick={as("png")}>Pages as Images</Command>
        <Command icon={PenLine} onClick={as("svg")}>Pages as SVG</Command>
        <Command icon={ImagePlus} disabled={tab.facts?.pictures === false} onClick={async () => {
          const dir = await host.pickFolder("Save Pictures To")
          const files = dir && (await runJob<string[]>("Extracting Pictures", "export.extract_images", { doc: tab.id, dir }))
          if (files) toast.success(files.length ? `${plural(files.length, "picture")} saved` : "There are no pictures in this document.")
        }}>Pictures Inside the Document</Command>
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
      <Section title="Compare This Document">
        <Row label="With Older"><Choice label="Older Version" value={target} onChange={setOther} options={others.map((o) => [o.id, o.doc.name] as const)} /></Row>
        <Row label="Look At"><Choice label="Compare By" value={mode} onChange={setMode} options={[["text", "Text"], ["visual", "Appearance"]]} /></Row>
        <Button onClick={() => void runCompare(target, tab.id, mode)}>Compare</Button>
      </Section>
      {s && (
        <Section title="Result">
          {([["Added", s.added], ["Removed", s.removed], ["Changed", s.changed], ["Pages Added", s.pages_added], ["Pages Removed", s.pages_removed]] as const).map(([l, n]) => (
            <div key={l} className="flex justify-between text-xs/relaxed"><span className="text-muted-foreground">{l}</span><span className="tabular-nums">{n}</span></div>
          ))}
        </Section>
      )}
    </>
  )
}
