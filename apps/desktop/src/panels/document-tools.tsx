import { ScrollArea } from "@/components/ui/scroll-area"
import {
  Accessibility, AlignJustify, Printer, Replace, Scaling, ScanLine, IdCard, Users, Archive, Clock, FileImage, FileLock, FileText, Globe, LockOpen, Table, Baseline, Droplets, FileDown, FileStack, Hash, ImagePlus, Images, Link2, ListChecks, ListTree, Lock, MousePointerClick, PaintBucket, PanelTop, ScanText, Scissors, SquareCheck,
  CircleDot, SquareDashed, SquarePen, Shrink, Signature, Stamp, TextCursorInput, Type, FileOutput, FileInput, Eraser, EyeOff, Grid2x2, Crop, Trash2, Upload, Download, RotateCcw, FileSearch, PenLine, ShieldCheck, type LucideIcon,
} from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { Check, Row, Section } from "@/components/parts"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { byId, isEnabled, openDialog, runAction } from "@/lib/actions"
import { attempt, change, confirm, IMAGES, runJob, setPrefs, work } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { showPanel } from "@/lib/sides"
import { patchTab, set, useStore, type Code, type Tab } from "@/lib/store"
import type { SearchHit } from "@/lib/types"
import { plural, stem } from "@/lib/utils"
import { imageAspect } from "@/tools/signatures"
import { reveal } from "@/viewer/api"
import { removeProtection } from "@/dialogs/security-dialogs"
import { useDocData } from "./document-parts"
import { HiddenText } from "./hidden-text"
import { ToolGrid } from "./markup-tools"
import { markMatches, Matches, type Match } from "./matches"
import { CodeFields, codeOf, nothingWanted, redactLook, WantedFields, wantedArgs, wantsAnything } from "./redaction"
import { Percent, StyleEditor } from "./style-editor"

function Command({ icon: Icon, children, onClick, id, disabled }: { icon: LucideIcon; children: React.ReactNode; onClick?: () => unknown; id?: string; disabled?: boolean }) {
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
          <Command icon={ScanLine} id="file.scan">Scan to PDF</Command>
          <Command icon={Replace} id="doc.replace">Replace Pages</Command>
          <Command icon={FileStack} id="file.merge">Merge PDFs and Files</Command>
        </div>
      </Section>
      <Section title="Shape">
        <div className="grid">
          <Command icon={Crop} id="doc.crop">Crop Pages</Command>
          <Command icon={Scaling} id="doc.resize">Change Page Size</Command>
          <Command icon={AlignJustify} id="doc.straighten">Straighten Scanned Pages</Command>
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
          <Command icon={Table} id="file.collect">Answers to a Spreadsheet</Command>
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
  const [wanted, setWanted] = useState(nothingWanted)
  const code = useStore((s) => s.prefs.redact_code)
  const [found, setFound] = useState<Match[] | null>(null)
  const strength = useStore((s) => s.prefs.styles.blur?.opacity ?? 0.5)
  const marks = tab.annots?.filter((a) => a.kind === "redact").length ?? 0
  const chosen = tab.annots?.filter((a) => a.kind === "redact" && tab.selected.includes(a.id)) ?? []
  const written = chosen[0]?.overlay_text ?? code.text
  const setCode = async (redact_code: Code) => {
    setPrefs({ redact_code })
    const ids = chosen.filter((a) => !a.locked && a.editable).map((a) => a.id)
    if (ids.length) await change("annot.update", { ids, patch: { overlay_text: "", ...redactLook({ ...useStore.getState().prefs, redact_code }) } })
  }
  const search = async () => {
    const hits = await attempt(() => work<SearchHit[]>("redact.find", { doc: tab.id, ...wantedArgs(wanted) }))
    if (hits) setFound(await markMatches(tab, hits))
  }
  const apply = async () => {
    if (!(await confirm(`Apply ${plural(marks, "Redaction")}?`, "Everything under the marks is permanently removed from the file, not just covered. Save under a new name if you need to keep the original." + (tab.fields?.some((f) => f.signed) ? " The signatures in this document are cleared, because the signed content changes." : ""), "Apply Redactions", true))) return
    const r = await change<{ regions: number }>("redact.apply")
    if (!r) return
    setFound(null)
    toast.success("Redactions applied", { description: "Metadata such as the author and dates may remain.", action: { label: "Check Now", onClick: () => openDialog({ kind: "sanitize" }) } })
  }
  return (
    <>
      <Section title="Redact">
        <ToolGrid items={[["redact", "Mark", SquareDashed], ["blackout", "Black Out", PaintBucket], ["whiteout", "White Out", Eraser]]} />
        <CodeFields value={written === code.text ? code : codeOf(written)} onChange={(c) => void setCode(c)} />
        <Button disabled={!marks} onClick={() => void apply()}>{marks ? `Apply ${plural(marks, "Redaction")}` : "Apply Redactions"}</Button>
        <FieldDescription>Mark draws a red outline and removes nothing until you apply it. Black Out and White Out remove the content right away and leave a black or a white box.</FieldDescription>
      </Section>
      <Section title="Find and Mark">
        <WantedFields value={wanted} onChange={setWanted} action={<Button variant="outline" className="flex-1" disabled={!wantsAnything(wanted)} onClick={() => void search()}><FileSearch />Mark Matches</Button>} />
        {found && <Matches tab={tab} list={found} onChange={setFound} />}
      </Section>
      <Section title="Blur and Pixelate">
        <ToolGrid items={[["blur", "Blur", Droplets], ["pixelate", "Pixelate", Grid2x2]]} />
        <Percent label="Strength" value={strength} onChange={(opacity) => setPrefs({ styles: { ...useStore.getState().prefs.styles, blur: { opacity } } })} />
        <FieldDescription>The original content is removed, but blurred text can sometimes be guessed. Use redaction for secrets.</FieldDescription>
      </Section>
      <Section title="Metadata"><Command icon={EyeOff} id="doc.sanitize">Find and Remove</Command></Section>
    </>
  )
}

const CIPHERS: Record<string, string> = { aes256: "AES-256", aes128: "AES-128", rc4_128: "RC4, 128-bit (Outdated)", rc4_40: "RC4, 40-bit (Outdated)" }
export function ProtectTools({ tab }: { tab: Tab }) {
  const now = useDocData<{ protected: boolean; has_open_password: boolean; has_owner_password: boolean; algorithm: string | null; pending: boolean; people: number | null }>(tab, "security.get")
  const fact = (label: string, value: string) => <Row label={label}><span className="w-full text-right text-xs/relaxed">{value}</span></Row>
  return (
    <>
      <Section title="This Document">
        {fact("Encryption", now?.protected ? (CIPHERS[now.algorithm ?? ""] ?? "Yes") : "None")}
        {fact("Opens", now?.people != null ? `For ${plural(now.people, "Person", "People")}` : now?.has_open_password ? "With a Password" : "For Anyone")}
        {fact("Limits", now?.has_owner_password ? "Set by the Author" : "None")}
        {now?.pending && <FieldDescription>Takes effect when you save.</FieldDescription>}
      </Section>
      <Section title="Encryption">
        <div className="grid">
          <Command icon={Lock} id="doc.protect">{now?.protected && now.people == null ? "Change Password or Limits" : "Protect with a Password"}</Command>
          <Command icon={Users} id="doc.lock">{now?.people != null ? "Change Who Can Open It" : "Lock to Certain People"}</Command>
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
          <Command icon={Archive} id="doc.preserve">Keep Signatures Checkable</Command>
          <Command icon={IdCard} id="doc.share_certificate">Share My Certificate</Command>
          <Command icon={ListChecks} disabled={tab.facts?.signed === false} onClick={() => showPanel("signatures")}>Check Signatures</Command>
        </div>
      </Section>
      <HiddenText tab={tab} />
      <Section title="Privacy">
        <div className="grid">
          <Command icon={SquareDashed} onClick={() => showPanel("redact")}>Redact Content</Command>
          <Command icon={EyeOff} id="doc.sanitize">Remove Metadata</Command>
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
        <Command icon={Printer} onClick={as("pdfx4")}>PDF/X for Print Shops</Command>
        <Command icon={Droplets} id="doc.inks">Ink Preview</Command>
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
