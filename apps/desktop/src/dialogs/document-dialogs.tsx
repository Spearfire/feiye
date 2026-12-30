import { ScrollArea } from "@/components/ui/scroll-area"
import { ArrowDown, ArrowUp, FileText, Plus, X } from "lucide-react"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Check, Choice, GroupedChoice, IconButton, NumberInput, Row, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Item, ItemActions, ItemContent, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { FieldDescription, FieldSet } from "@/components/ui/field"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { adopt, attempt, change, confirm, OPENABLE, openFiles, PDF, probe, refresh, runJob, work } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { PAPERS } from "@/lib/pages"
import { isOpen } from "@/lib/sides"
import { get, type Tab } from "@/lib/store"
import type { DocState } from "@/lib/types"
import { fileName, formatBytes, formatDate, parsePages, plural, stem } from "@/lib/utils"
import { selectedPages } from "@/tools/page-selection"
import { usePress } from "./ink-dialog"
import { close, closeIf, Labelled, Modal, Radios, usePageRange } from "./modal"
import { useProtection } from "./protection"

export const openAction = (path: string) => ({ action: { label: "Show in Folder", onClick: () => void attempt(() => call("platform.reveal", { path })) } })

interface Info {
  title: string; author: string; subject: string; keywords: string; creator: string; producer: string; created: string | null; modified: string | null; version: string; file_size: number
  page_sizes: { width: number; height: number; count: number }[]; tagged: boolean; linearized: boolean; conformance?: string | null; signed: boolean; has_form: boolean; has_javascript: boolean
  fonts: { name: string; type: string; embedded: boolean; subset: boolean }[]; custom: Record<string, string>
}
export function PropertiesDialog({ tab }: { tab: Tab }) {
  const [info, setInfo] = useState<Info | null>(null)
  const [edit, setEdit] = useState<Partial<Info>>({})
  const units = get().prefs.units
  useEffect(() => void attempt(async () => setInfo(await call<Info>("info.get", { doc: tab.id }))), [tab.id])
  const len = (pt: number) => (units === "mm" ? `${Math.round((pt * 25.4) / 72)}` : units === "in" ? `${+(pt / 72).toFixed(2)}` : `${Math.round(pt)}`)
  const fact = (l: string, v: React.ReactNode) => (
    <div key={l} className="grid grid-cols-[140px_minmax(0,1fr)] gap-3 text-xs/relaxed"><span className="text-muted-foreground">{l}</span><span className="min-w-0 break-words select-text">{v || "None"}</span></div>
  )
  const s = tab.doc.security
  return (
    <Modal title="Document Properties" width={600} action="Save Changes" disabled={!Object.keys(edit).length} onAction={async () => closeIf(await change("info.set", edit))}>
      <Tabs defaultValue="about" className="h-105 gap-4">
        <TabsList className="grid w-full grid-cols-4"><TabsTrigger value="about">Description</TabsTrigger><TabsTrigger value="file">File</TabsTrigger><TabsTrigger value="fonts">Fonts</TabsTrigger><TabsTrigger value="security">Security</TabsTrigger></TabsList>
        {info && (
          <>
            <TabsContent value="about" className="grid content-start gap-3">
              {(["title", "author", "subject", "keywords"] as const).map((k) => (
                <Row key={k} label={k[0].toUpperCase() + k.slice(1)}><TextInput aria-label={k} value={edit[k] ?? info[k] ?? ""} onChange={(e) => setEdit({ ...edit, [k]: e.target.value })} /></Row>
              ))}
              {Object.entries(info.custom ?? {}).map(([k, v]) => <Row key={k} label={k}><span className="min-w-0 break-words select-text text-xs/relaxed">{v}</span></Row>)}
            </TabsContent>
            <TabsContent value="file" className="flex min-h-0 flex-col"><ScrollArea className="-mx-4"><div className="grid content-start gap-3 px-4">
              {fact("Location", tab.doc.path ?? "Not Saved Yet")}
              {fact("Size", formatBytes(info.file_size))}
              {fact("Pages", tab.doc.page_count.toLocaleString())}
              {fact("Page Size", info.page_sizes.slice(0, 4).map((p) => `${len(p.width)} × ${len(p.height)} ${units}${info.page_sizes.length > 1 ? ` (${p.count})` : ""}`).join(", ") + (info.page_sizes.length > 4 ? ", and others" : ""))}
              {fact("PDF Version", info.version)}
              {fact("Standard", info.conformance)}
              {fact("Created", formatDate(info.created))}
              {fact("Changed", formatDate(info.modified))}
              {fact("Made With", info.creator)}
              {fact("PDF Producer", info.producer)}
              {fact("Fast Web View", info.linearized ? "Yes" : "No")}
              {fact("Tagged for Accessibility", info.tagged ? "Yes" : "No")}
              {fact("Contains", [info.has_form && "form fields", info.signed && "signatures", info.has_javascript && "scripts (never run)"].filter(Boolean).join(", "))}
            </div></ScrollArea></TabsContent>
            <TabsContent value="fonts" className="flex min-h-0 flex-col"><ScrollArea className="-mx-4"><div className="px-4">
              {!info.fonts.length && <p className="text-muted-foreground text-xs/relaxed">This document uses no fonts.</p>}
              {info.fonts.map((f, i) => (
                <div key={i} className="flex h-9 items-center justify-between gap-4 border-b text-xs/relaxed last:border-0"><span className="truncate select-text">{f.name}</span><span className="text-muted-foreground shrink-0 text-xs">{f.type}{f.embedded ? (f.subset ? ", embedded subset" : ", embedded") : ", not embedded"}</span></div>
              ))}
            </div></ScrollArea></TabsContent>
            <TabsContent value="security" className="grid content-start gap-3">
              {fact("Protection", s ? "Password" : "None")}
              {([["Printing", "print"], ["Changing", "modify"], ["Copying Text", "copy"], ["Commenting", "annotate"], ["Filling in Forms", "fill_forms"], ["Organizing Pages", "assemble"]] as const).map(([l, k]) => fact(l, !s || s.owner || s[k] ? "Allowed" : "Not Allowed"))}
            </TabsContent>
          </>
        )}
      </Tabs>
    </Modal>
  )
}

export const GROUPS = [
  ["PDF", [["pdf", "PDF"], ["pdfa2b", "PDF/A, for Archiving"], ["pdfx4", "PDF/X, for Print Shops"], ["pdf_image", "PDF with Pages as Images"]]],
  ["Documents", [["docx", "Word"], ["rtf", "Rich Text"], ["html", "Web Page"], ["md", "Markdown"], ["txt", "Plain Text"], ["csv", "Tables as CSV"]]],
  ["Images", [["png", "PNG"], ["jpg", "JPEG"], ["tiff", "TIFF"], ["webp", "WebP"], ["bmp", "BMP"], ["svg", "SVG"]]],
] as const
const FORMATS = GROUPS.flatMap((g) => [...g[1]])
export type Format = (typeof FORMATS)[number][0]
export const IMAGE = ["png", "jpg", "tiff", "webp", "bmp"]
const VERSIONS = [["keep", "Same as This Document"], ["2.0", "PDF 2.0, Newest"], ["1.7", "PDF 1.7, Acrobat 8 and Later"], ["1.6", "PDF 1.6, Acrobat 7 and Later"], ["1.5", "PDF 1.5, Acrobat 6 and Later"], ["1.4", "PDF 1.4, Acrobat 5 and Later"]] as const

export function ExportDialog({ tab, format: first, protect: locked }: { tab: Tab; format?: string; protect?: boolean }) {
  const [format, setFormat] = useState<Format>(FORMATS.find((f) => f[0] === first)?.[0] ?? "pdf")
  const [dpi, setDpi] = useState(150)
  const [color, setColor] = useState<"rgb" | "gray" | "mono">("rgb")
  const [quality, setQuality] = useState(85)
  const [multipage, setMultipage] = useState(true)
  const [transparent, setTransparent] = useState(false)
  const [annotations, setAnnotations] = useState(true)
  const [layout, setLayout] = useState(true)
  const [version, setVersion] = useState<(typeof VERSIONS)[number][0]>("keep")
  const [flatten, setFlatten] = useState(false)
  const [sanitize, setSanitize] = useState(false)
  const [reduce, setReduce] = useState(false)
  const [protect, setProtect] = useState(!!locked)
  const protection = useProtection()
  const range = usePageRange(tab)
  const press = usePress(tab, format === "pdfx4")
  const image = IMAGE.includes(format)
  const pdf = format === "pdf"
  const tone = color === "mono" && format !== "tiff" ? "gray" : color
  const geo = tab.geometry[range.pages?.[0] ?? tab.view.page]
  const marks = tab.annots?.filter((a) => a.kind === "redact").length ?? 0
  const go = async () => {
    if (marks && !(await confirm("Export with Redactions Still Marked?", `What is under ${plural(marks, "redaction mark")} can still be read in the exported file. Apply the redactions first to remove it.`, "Export Anyway"))) return
    let files: string[] | undefined
    if (image) {
      const dir = await host.pickFolder("Save Images To")
      if (!dir) return
      close()
      files = await runJob("Exporting", "export.images", { doc: tab.id, dir, name: "{name} {page}", format, pages: range.pages, dpi, color: tone, quality, multipage, transparent, annotations })
    } else {
      const ext = format.startsWith("pdf") ? "pdf" : format
      const path = await host.pickSave({ title: "Export", name: `${stem(tab.doc.name)}${ext === "pdf" ? (pdf && protect ? " (protected)" : " (export)") : ""}.${ext}`, filters: [{ name: FORMATS.find((f) => f[0] === format)![1], extensions: [ext] }] })
      if (!path) return
      close()
      files = pdf
        ? await runJob("Exporting", "export.pdf", { doc: tab.id, path, pages: range.pages, version: version === "keep" ? undefined : version, flatten, sanitize, reduce, protect: protect ? protection.value : undefined })
        : await runJob("Exporting", "export.file", { doc: tab.id, path, format, pages: range.pages, options: { dpi, layout, page_breaks: true, profile: format === "pdfx4" ? press.path : null } })
    }
    if (files?.length) toast.success(files.length === 1 ? `Exported ${fileName(files[0])}` : `Exported ${plural(files.length, "file")}`, openAction(files[0]))
  }
  return (
    <Modal title="Export" width={480} action="Export" disabled={!range.ok || (pdf && protect && !protection.ok) || (format === "pdfx4" && !(press.ready && press.exact))} onAction={go}>
      <Row label="Format"><GroupedChoice label="Format" value={format} onChange={setFormat} groups={GROUPS} /></Row>
      {format === "pdfx4" && <Row label="Press Profile">{press.ui}</Row>}
      {pdf && <Row label="Compatibility"><Choice label="Compatibility" value={version} onChange={setVersion} options={VERSIONS} /></Row>}
      {range.ui && <Labelled label="Pages">{range.ui}</Labelled>}
      {pdf && (
        <>
          <Check label="Reduce File Size" checked={reduce} onChange={setReduce} />
          <Check label="Make Comments and Form Fields Permanent" checked={flatten} onChange={setFlatten} />
          <Check label="Remove Metadata" checked={sanitize} onChange={setSanitize} />
          <Check label="Protect with a Password" checked={protect} onChange={setProtect} />
          {protect && <FieldSet className="rounded-md border p-3">{protection.ui}</FieldSet>}
          {sanitize && <FieldDescription>Comments, bookmarks and the searchable text behind scans stay. Choose these one by one under Remove Metadata in the Document menu.</FieldDescription>}
        </>
      )}
      {tab.doc.security && !(pdf && protect) && <FieldDescription>The exported file is not protected, although this document is.</FieldDescription>}
      {(image || format === "pdf_image") && (
        <>
          <Row label="Resolution"><NumberInput label="Resolution" unit="dpi" min={10} max={2400} step={10} value={dpi} onChange={setDpi} /></Row>
          <FieldDescription className="-mt-2 text-right tabular-nums">{Math.round((geo.width / 72) * dpi).toLocaleString()} × {Math.round((geo.height / 72) * dpi).toLocaleString()} pixels</FieldDescription>
        </>
      )}
      {image && (
        <>
          <Row label="Color"><Choice label="Color" value={tone} onChange={setColor} options={[["rgb", "Color"], ["gray", "Black and White"], ...(format === "tiff" ? [["mono", "Black Dots, for Fax"] as const] : [])]} /></Row>
          {format === "jpg" && <Row label="Quality"><NumberInput label="Quality" unit="%" min={1} max={100} value={quality} onChange={setQuality} /></Row>}
          {format === "tiff" && <Check label="All Pages in One File" checked={multipage} onChange={setMultipage} />}
          {(format === "png" || format === "webp") && <Check label="Transparent Background" checked={transparent} onChange={setTransparent} />}
          <Check label="Include Comments and Fields" checked={annotations} onChange={setAnnotations} />
        </>
      )}
      {["txt", "html"].includes(format) && <Check label="Keep the Page Layout" checked={layout} onChange={setLayout} />}
      {format === "pdfa2b" && <FieldDescription>Keeps the document readable for decades. All fonts must be embedded in it.</FieldDescription>}
      {format === "pdfx4" && <FieldDescription>Ask the print shop which color profile its press uses. All fonts must be embedded in the document, and comments and fields have to be flattened first.</FieldDescription>}
    </Modal>
  )
}

export function OptimizeDialog({ tab }: { tab: Tab }) {
  const [audit, setAudit] = useState<{ category: string; bytes: number }[]>([])
  const [preset, setPreset] = useState<"light" | "balanced" | "strong">("balanced")
  const [gray, setGray] = useState(false)
  const [flat, setFlat] = useState(false)
  useEffect(() => void attempt(async () => setAudit(await call("optimize.audit", { doc: tab.id }))), [tab.id])
  const total = audit.reduce((s, a) => s + a.bytes, 0)
  return (
    <Modal title="Reduce File Size" action="Reduce" onAction={async () => {
      close()
      const r = await runJob<{ before: number; after: number }>("Reducing File Size", "optimize.run", { doc: tab.id, preset, gray, flatten_forms: flat })
      if (!r) return
      await refresh(tab.id)
      toast.success(r.after < r.before ? `${formatBytes(r.before)} reduced to ${formatBytes(r.after)}` : "This document is already as small as it gets.", { description: r.after < r.before ? "Save to keep the smaller version." : undefined })
    }}>
      {total > 0 && (
        <div className="grid gap-2">
          {audit.filter((a) => a.bytes > 0).sort((a, b) => b.bytes - a.bytes).slice(0, 6).map((a) => (
            <div key={a.category} className="grid grid-cols-[auto_1fr_64px] items-center gap-3 text-xs/relaxed">
              <span className="text-muted-foreground w-49 first-letter:uppercase">{a.category}</span>
              <span className="bg-muted h-2 overflow-hidden rounded-full"><span className="bg-primary block h-full rounded-full" style={{ width: `${Math.max(1, (a.bytes / total) * 100)}%` }} /></span>
              <span className="text-right text-xs tabular-nums">{formatBytes(a.bytes)}</span>
            </div>
          ))}
        </div>
      )}
      <Radios label="Strength" value={preset} onChange={setPreset} options={[["light", "Light: nothing visible changes"], ["balanced", "Balanced: images at 150 dpi, good on screen and paper"], ["strong", "Strong: images at 96 dpi, for email"]]} />
      <Check label="Make Images Black and White" checked={gray} onChange={setGray} />
      <Check label="Flatten Form Fields" checked={flat} onChange={setFlat} />
    </Modal>
  )
}

interface Part { doc?: number; path?: string; password?: string; name: string; count: number; text: string }
export function MergeDialog() {
  const { tabs, active } = get()
  const fromTab = (t: Tab): Part => ({ doc: t.id, name: t.doc.name, count: t.doc.page_count, text: "" })
  const [parts, setParts] = useState<Part[]>(tabs.filter((t) => t.id === active).map(fromTab))
  const [bookmarks, setBookmarks] = useState(true)
  const others = tabs.filter((t) => !parts.some((p) => p.doc === t.id))
  const patch = (i: number, p: Partial<Part>) => setParts(parts.map((o, k) => (k === i ? { ...o, ...p } : o)))
  const move = (i: number, d: number) => {
    const next = [...parts]
    next.splice(i + d, 0, ...next.splice(i, 1))
    setParts(next)
  }
  const add = async () => {
    const more = await host.pickOpen({ title: "Add Files", multiple: true, filters: OPENABLE })
    for (const path of more) {
      const found = await probe(path)
      if (found) setParts((l) => [...l, { path, password: found.password, name: fileName(path), count: found.page_count, text: "" }])
    }
  }
  const pages = parts.map((p) => (p.text.trim() ? parsePages(p.text, p.count) : undefined))
  return (
    <Modal title="Merge PDFs and Files" width={560} action="Merge" disabled={parts.length < 2 || pages.includes(null)} onAction={async () => {
      const files = parts.map((p, i) => ({ doc: p.doc, path: p.path, password: p.password, pages: pages[i] ?? undefined }))
      if (await adopt(attempt(() => work<DocState>("doc.merge", { files, bookmarks })))) close()
    }}>
      {!parts.length && <FieldDescription>Add at least two files. Pictures become pages.</FieldDescription>}
      <ItemGroup className="gap-2">
        {parts.map((p, i) => (
          <Item key={`${p.doc ?? p.path}${i}`} variant="outline" size="xs" role="listitem">
            <ItemMedia variant="icon"><FileText /></ItemMedia>
            <ItemContent className="min-w-0"><ItemTitle className="block w-full truncate" title={p.path ?? p.name}>{p.name}</ItemTitle></ItemContent>
            <ItemActions className="gap-1">
              <TextInput aria-label={`Pages of ${p.name}`} aria-invalid={pages[i] === null} className="w-28" placeholder={p.count > 1 ? `All ${p.count} Pages` : "1 page"} disabled={p.count < 2} value={p.text} onChange={(e) => patch(i, { text: e.target.value })} />
              <IconButton type="button" icon={ArrowUp} label="Move Up" disabled={!i} onClick={() => move(i, -1)} />
              <IconButton type="button" icon={ArrowDown} label="Move Down" disabled={i === parts.length - 1} onClick={() => move(i, 1)} />
              <IconButton type="button" icon={X} label="Leave Out" onClick={() => setParts(parts.filter((_, j) => j !== i))} />
            </ItemActions>
          </Item>
        ))}
      </ItemGroup>
      <div className="flex gap-2">
        <Button type="button" variant="outline" className="flex-1" onClick={() => void add()}><Plus />Add Files</Button>
        {others.length > 0 && <Button type="button" variant="outline" className="flex-1" onClick={() => setParts([...parts, ...others.map(fromTab)])}><Plus />Add Open Files</Button>}
      </div>
      <Check label="Add a Bookmark for Each File" checked={bookmarks} onChange={setBookmarks} />
    </Modal>
  )
}

export function useOcrLanguage(wanted = true) {
  const [languages, setLanguages] = useState<{ id: string; name: string }[] | null>(null)
  const [chosen, setLanguage] = useState("")
  useEffect(() => {
    if (!wanted || languages) return
    void attempt(async () => {
      const l = await call<{ id: string; name: string }[]>("ocr.languages")
      setLanguages(l)
    })
  }, [wanted, languages])
  const none = languages?.length === 0
  const language = (languages?.find((l) => l.id === chosen) ?? languages?.[0])?.id ?? ""
  const ui = none ? <FieldDescription>Windows has no text recognition language installed. Add one under Settings, Time and language, Language and region.</FieldDescription>
    : <Row label="Language"><Choice label="Language" value={language} onChange={setLanguage} options={(languages ?? []).map((l) => [l.id, l.name] as const)} /></Row>
  return { language, setLanguage, none, ui }
}
export function OcrDialog({ tab }: { tab: Tab }) {
  const { language, none, ui } = useOcrLanguage()
  const [skip, setSkip] = useState(true)
  const range = usePageRange(tab)
  return (
    <Modal title="Recognize Text" note="Makes scanned pages searchable. Everything happens on this computer." action="Recognize" disabled={!language || !range.ok} onAction={async () => {
      close()
      const r = await runJob<{ pages: number }>("Recognizing Text", "ocr.run", { doc: tab.id, pages: range.pages, language, skip_text_pages: skip })
      if (!r) return
      await refresh(tab.id)
      toast.success(r.pages ? `Text recognized on ${plural(r.pages, "page")}` : "No scanned pages found.")
    }}>
      {ui}
      {!none && (
        <>
          <Check label="Skip Pages That Already Have Text" checked={skip} onChange={setSkip} />
          {range.ui && <Labelled label="Pages">{range.ui}</Labelled>}
        </>
      )}
    </Modal>
  )
}

const SIZES = { same: ["Same as This Page", 0, 0], ...PAPERS } as const
export function InsertDialog({ tab }: { tab: Tab }) {
  const [what, setWhat] = useState<"file" | "blank">("file")
  const [where, setWhere] = useState<"after" | "before" | "start" | "end">("after")
  const [page, setPage] = useState(() => (isOpen("pages") ? (selectedPages(tab.id).at(-1) ?? tab.view.page) : tab.view.page) + 1)
  const [size, setSize] = useState<keyof typeof SIZES>("same")
  const [count, setCount] = useState(1)
  const at = where === "start" ? 0 : where === "end" ? tab.doc.page_count : where === "before" ? page - 1 : page
  const go = async () => {
    if (what === "blank") {
      const [, w, h] = SIZES[size]
      const g = tab.geometry[page - 1]
      return closeIf(await change("page.insert_blank", { at, width: w || g.width, height: h || g.height, count }))
    }
    let to = at
    for (const path of await host.pickOpen({ title: "Insert Pages From", multiple: true, filters: OPENABLE })) {
      const found = await probe(path)
      if (found) to += (await change<number>("page.insert_file", { at: to, path, password: found.password })) ?? 0
    }
    if (to > at) close()
  }
  return (
    <Modal title="Insert Pages" action={what === "file" ? "Choose Files" : "Insert"} onAction={go}>
      <Row label="Insert"><Choice label="Insert" value={what} onChange={setWhat} options={[["file", "PDF Files or Images"], ["blank", "Blank Pages"]]} /></Row>
      {what === "blank" && (
        <>
          <Row label="Size"><Choice label="Page Size" value={size} onChange={setSize} options={(Object.keys(SIZES) as (keyof typeof SIZES)[]).map((k) => [k, SIZES[k][0]] as const)} /></Row>
          <Row label="How Many"><NumberInput label="How Many" min={1} max={500} value={count} onChange={(v) => setCount(Math.round(v))} /></Row>
        </>
      )}
      <Row label="Where"><Choice label="Where" value={where} onChange={setWhere} options={[["after", "After Page"], ["before", "Before Page"], ["start", "At the Start"], ["end", "At the End"]]} /></Row>
      {(where === "after" || where === "before") && <Row label="Page"><NumberInput label="Page" min={1} max={tab.doc.page_count} value={page} onChange={(v) => setPage(Math.round(v))} /></Row>}
    </Modal>
  )
}

export function ExtractDialog({ tab, split }: { tab: Tab; split?: boolean }) {
  const mode = split ? "split" : "extract"
  const [separate, setSeparate] = useState(false)
  const [remove, setRemove] = useState(false)
  const [by, setBy] = useState<"every" | "max_mb" | "bookmarks">("every")
  const [n, setN] = useState(1)
  const [mb, setMb] = useState(10)
  const range = usePageRange(tab, "current")
  const go = async () => {
    let files: string[] | undefined
    if (mode === "extract") {
      const path = await host.pickSave({ title: "Save Pages As", name: `${stem(tab.doc.name)} (pages).pdf`, filters: PDF })
      if (!path) return
      const pages = range.pages ?? Array.from({ length: tab.doc.page_count }, (_, i) => i)
      files = await change<string[]>("page.extract", { pages, path, separate, delete_after: remove })
    } else {
      const dir = await host.pickFolder("Save the Parts To")
      if (!dir) return
      files = await change<string[]>("page.split", { dir, prefix: stem(tab.doc.name), mode: by === "every" ? { every: n } : by === "max_mb" ? { max_mb: mb } : { bookmarks: true } })
    }
    if (!files) return
    close()
    toast.success(files.length === 1 ? `Saved ${fileName(files[0])}` : `Saved ${plural(files.length, "file")}`, files.length === 1 ? { action: { label: "Open", onClick: () => void openFiles(files) } } : openAction(files[0]))
  }
  return (
    <Modal title={split ? "Split Document" : "Extract Pages"} action={split ? "Split" : "Extract"} disabled={mode === "extract" && !range.ok} onAction={go}>
      {mode === "extract" ? (
        <>
          {range.ui && <Labelled label="Pages">{range.ui}</Labelled>}
          <Check label="Save Each Page as Its Own File" checked={separate} onChange={setSeparate} />
          <Check label="Then Remove These Pages from This Document" checked={remove} disabled={range.count >= tab.doc.page_count} onChange={setRemove} />
        </>
      ) : (
        <>
          <Row label="Split"><Choice label="Split By" value={by} onChange={setBy} options={[["every", "Every Few Pages"], ["max_mb", "By File Size"], ["bookmarks", "At Top-Level Bookmarks"]]} /></Row>
          {by === "every" && <Row label="Pages in Each Part"><NumberInput label="Pages in Each Part" min={1} max={tab.doc.page_count} value={n} onChange={(v) => setN(Math.round(v))} /></Row>}
          {by === "max_mb" && <Row label="Largest Part"><NumberInput label="Largest Part" unit="MB" min={0.1} value={mb} onChange={setMb} /></Row>}
        </>
      )}
    </Modal>
  )
}
