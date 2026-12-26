/** Makes a document work with screen readers: structure, language, title and descriptions. */
import { CircleAlert, CircleCheck } from "lucide-react"
import { useEffect, useRef, useState } from "react"
import { Choice, Row, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { attempt, change, confirm, refresh, runJob } from "@/lib/docs"
import { PageTransform } from "@/lib/geometry"
import { call, host } from "@/lib/host"
import { set, type Tab } from "@/lib/store"
import type { Rect } from "@/lib/types"
import { plural } from "@/lib/utils"
import { closeIf, Labelled, Modal } from "./modal"

interface Report {
  tagged: boolean; language: string; headings: number; silent_pages: number[]; signed: boolean
  figures: { id: string; page: number | null; rect: Rect | null; alt: string }[]
}
const LANGUAGES = ["ar", "zh", "cs", "da", "nl", "en", "fi", "fr", "de", "el", "he", "hi", "hu", "id", "it", "ja", "ko", "nb", "pl", "pt", "ro", "ru", "es", "sv", "th", "tr", "uk", "vi"]
const nameOf = (code: string) => new Intl.DisplayNames(["en"], { type: "language" }).of(code) ?? code
const languages = (now: string) => {
  const codes = !now || LANGUAGES.includes(now) ? LANGUAGES : [...LANGUAGES, now]
  return codes.map((c) => [c, nameOf(c)] as const).sort((a, b) => a[1].localeCompare(b[1]))
}

export function AccessDialog({ tab }: { tab: Tab }) {
  const [report, setReport] = useState<Report | null>(null)
  const [language, setLanguage] = useState("")
  const [title, setTitle] = useState("")
  const [was, setWas] = useState("")
  const [alt, setAlt] = useState<Record<string, string>>({})
  const [labels, setLabels] = useState<Record<string, string>>({})
  const load = () => attempt(async () => {
    const [r, info] = await Promise.all([call<Report>("access.check", { doc: tab.id }), call<{ title: string }>("info.get", { doc: tab.id })])
    let known = r.language
    try {
      nameOf(known || "en")
    } catch {
      known = ""
    }
    setReport(r)
    setWas(info.title)
    setTitle((t) => t || info.title || tab.doc.name.replace(/\.pdf$/i, ""))
    setLanguage((l) => l || known || navigator.language.split("-")[0])
  })
  useEffect(() => void load(), [tab.id])
  if (!report) return null

  // Buttons of one group share their description.
  const fields = (tab.fields ?? []).filter((f, i, all) => f.kind !== "signature" && all.findIndex((o) => o.name === f.name) === i)
  const bare = report.figures.filter((f) => !(alt[f.id] ?? f.alt).trim()).length
  const mute = fields.filter((f) => !(labels[f.id] ?? f.label).trim()).length
  const silent = report.silent_pages.length
  const changed = language !== report.language || title !== was || Object.keys(alt).length > 0 || Object.keys(labels).length > 0

  const tag = async (replace: boolean) => {
    const r = await runJob<{ elements: number }>("Adding accessibility tags", "access.tag", { doc: tab.id, language, title, replace })
    if (!r) return
    if (Object.keys(labels).length) await change("access.set", { labels })
    await refresh(tab.id)
    setAlt({})
    setLabels({})
    await load()
  }
  const again = async () => {
    if (await confirm("Build the tags again?", "The structure is worked out from the page. Tags and picture descriptions the document has now are lost.", "Build again")) await tag(true)
  }
  const state = (ok: boolean, name: string, text: string, action?: React.ReactNode) => (
    <Item key={name} variant="outline" size="xs" role="listitem">
      <ItemMedia variant="icon">{ok ? <CircleCheck className="text-muted-foreground" /> : <CircleAlert />}</ItemMedia>
      <ItemContent><ItemTitle>{name}</ItemTitle><ItemDescription>{text}</ItemDescription></ItemContent>
      {action && <ItemActions>{action}</ItemActions>}
    </Item>
  )
  return (
    <Modal title="Accessibility" note="Lets screen readers read this document in the right order." width={560}
      action={report.tagged ? "Save" : "Add tags"} disabled={!language || !title.trim() || (report.tagged ? !changed : report.signed)}
      onAction={async () => (report.tagged ? closeIf(await change("access.set", { language, title, alt, labels })) : tag(false))}>
      <ItemGroup className="gap-1.5">
        {state(report.tagged, "Structure", report.tagged ? (report.headings ? `Tagged, with ${plural(report.headings, "heading")}.` : "Tagged.") : report.signed ? "Not tagged. Tags would break the signature." : "Not tagged. Headings, lists, tables and pictures are found for you.",
          report.tagged && !report.signed && <Button type="button" variant="outline" size="sm" onClick={() => void again()}>Build again</Button>)}
        {silent > 0 && state(false, "Text", `${plural(silent, "page has", "pages have")} no text, only a picture or nothing at all.`,
          <Button type="button" variant="outline" size="sm" onClick={() => set({ dialog: { kind: "ocr" } })}>Recognize text</Button>)}
        {report.figures.length > 0 && state(!bare, "Pictures", bare ? `${bare} of ${report.figures.length} need a description.` : "All have a description.")}
        {fields.length > 0 && state(!mute, "Form fields", mute ? `${mute} of ${fields.length} need a description.` : "All have a description.")}
      </ItemGroup>
      <div className="grid gap-3">
        <Row label="Language"><Choice label="Language" value={language} onChange={setLanguage} options={languages(language)} /></Row>
        <Row label="Title"><TextInput aria-label="Title" value={title} onChange={(e) => setTitle(e.target.value)} /></Row>
      </div>
      {report.figures.length > 0 && (
        <Labelled label="Picture descriptions">
          <ItemGroup className="gap-1.5">
            {report.figures.map((f, i) => (
              <Item key={f.id} variant="outline" size="xs" role="listitem">
                <Glimpse tab={tab} page={f.page} rect={f.rect} />
                <ItemContent><TextInput aria-label={`Description of picture ${i + 1}`} placeholder={f.page === null ? "What it shows" : `What it shows (page ${f.page + 1})`} value={alt[f.id] ?? f.alt} onChange={(e) => setAlt({ ...alt, [f.id]: e.target.value })} /></ItemContent>
              </Item>
            ))}
          </ItemGroup>
        </Labelled>
      )}
      {fields.length > 0 && (
        <Labelled label="Field descriptions">
          <div className="grid gap-3">{fields.map((f) => (
            <Row key={f.id} label={f.name}><TextInput aria-label={`Description of ${f.name}`} placeholder="What to fill in" value={labels[f.id] ?? f.label} onChange={(e) => setLabels({ ...labels, [f.id]: e.target.value })} /></Row>
          ))}</div>
        </Labelled>
      )}
      {!report.tagged && !report.signed && <FieldDescription>Pictures can be described once the tags are there. Check the result with a screen reader if it has to meet a standard.</FieldDescription>}
    </Modal>
  )
}

const BOX = [72, 48] as const
/** The described part of the page, small. */
function Glimpse({ tab, page, rect }: { tab: Tab; page: number | null; rect: Rect | null }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const key = `${tab.id} ${tab.exact} ${page} ${rect}`
  useEffect(() => void attempt(async () => {
    const c = ref.current
    if (page === null || !rect || !c) return
    const b = new PageTransform(tab.geometry[page], 1, 0).box(rect)
    const scale = Math.min(BOX[0] / b.width, BOX[1] / b.height) * 2
    const tile = [b.left, b.top, b.width, b.height].map((v) => Math.max(0, Math.round(v * scale)))
    const buf = await host.bytes("page.render", { doc: tab.id, page, scale, turns: 0, tile })
    const [x, y] = new Uint32Array(buf, 0, 2)
    c.width = x
    c.height = y
    c.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(buf, 8), x, y), 0, 0)
  }), [key])
  return <ItemMedia className="bg-muted h-12 w-18 shrink-0 overflow-hidden rounded-sm"><canvas ref={ref} aria-hidden className="max-h-full max-w-full" /></ItemMedia>
}
