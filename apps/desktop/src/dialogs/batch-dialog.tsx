import { ScrollArea } from "@/components/ui/scroll-area"
import { Check as Done, Save, Trash2, TriangleAlert } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { Check, Choice, GroupedChoice, IconButton, NumberInput, Row, Section, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription, FieldSet } from "@/components/ui/field"
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { Progress } from "@/components/ui/progress"
import { copyText } from "@/lib/clipboard"
import { attempt, runJob, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { useStore, type Code, type Wanted } from "@/lib/store"
import { plural } from "@/lib/utils"
import { CodeFields, nothingWanted, redactLook, WantedFields, wantedArgs, wantsAnything } from "@/panels/redaction"
import { useDecor, type Decor, type DecorState } from "./content-dialogs"
import { GROUPS, IMAGE, openAction, useOcrLanguage, type Format } from "./document-dialogs"
import { useFiles } from "./file-list"
import { close, Modal } from "./modal"
import { useProtection } from "./protection"

interface Outcome { name: string; files: string[]; bates: [string, string] | null; redacted: number | null; note: string | null; error: string | null }
const DECOR = ["header_footer", "watermark", "background", "bates"] as const
type StepId = Decor | "straighten" | "ocr" | "redact" | "flatten" | "sanitize" | "reduce" | "protect"
type Strength = "light" | "balanced" | "strong"
/** Everything a batch does except the files it does it to. Passwords are left out on purpose. */
export interface Recipe {
  name: string
  on: StepId[]
  format: Format
  dpi: number
  file_name: string
  strength: Strength
  language: string
  decor: Partial<Record<Decor, DecorState>>
  wanted: Wanted
  code: Code
}

export function BatchDialog({ bates }: { bates?: boolean }) {
  const prefs = useStore((s) => s.prefs)
  const files = useFiles()
  const [on, setOn] = useState<StepId[]>(bates ? ["bates"] : [])
  const [format, setFormat] = useState<Format>("pdf")
  const [dpi, setDpi] = useState(150)
  const [name, setName] = useState("{name}")
  const [strength, setStrength] = useState<Strength>("balanced")
  const [wanted, setWanted] = useState(nothingWanted)
  const [code, setCode] = useState(prefs.redact_code)
  const ocr = useOcrLanguage(on.includes("ocr"))
  const [results, setResults] = useState<Outcome[] | null>(null)
  const [running, setRunning] = useState(false)
  const job = useStore((s) => s.jobs.find((j) => j.label === "Batch"))
  const decor = { header_footer: useDecor("header_footer"), watermark: useDecor("watermark"), background: useDecor("background"), bates: useDecor("bates") }
  const protection = useProtection()

  const load = (r: Recipe) => {
    setOn(r.on)
    setFormat(r.format)
    setDpi(r.dpi)
    setName(r.file_name)
    setStrength(r.strength)
    setWanted(r.wanted)
    setCode(r.code)
    ocr.setLanguage(r.language)
    for (const id of DECOR) decor[id].load(r.decor[id])
  }
  const recipe = (): Omit<Recipe, "name"> => ({
    on, format, dpi, file_name: name, strength, language: ocr.language, wanted, code, decor: Object.fromEntries(DECOR.filter((id) => on.includes(id)).map((id) => [id, decor[id].state])),
  })

  const all: { id: StepId; label: string; command: string; args?: object; ok?: boolean; ui?: React.ReactNode }[] = [
    { id: "straighten", label: "Straighten Scanned Pages", command: "page.straighten" },
    ...DECOR.map((id) => ({ id, label: decor[id].title, command: `decor.${id}`, args: decor[id].args, ok: decor[id].ok, ui: decor[id].ui })),
    { id: "ocr", label: "Recognize Text in Scans", command: "ocr.run", args: { language: ocr.language, skip_text_pages: true }, ok: !!ocr.language, ui: ocr.ui },
    {
      id: "redact", label: "Find and Redact", command: "redact.matches", args: { ...wantedArgs(wanted), look: redactLook(prefs, code) }, ok: wantsAnything(wanted),
      ui: <><WantedFields value={wanted} onChange={setWanted} /><CodeFields value={code} onChange={setCode} /><FieldDescription>What is found is removed from the new files for good. Check them before you send them on.</FieldDescription></>,
    },
    { id: "flatten", label: "Make Comments and Fields Permanent", command: "annot.flatten", args: { forms: true } },
    { id: "sanitize", label: "Remove Metadata", command: "sanitize.apply" },
    {
      id: "reduce", label: "Reduce File Size", command: "optimize.run", args: { preset: strength },
      ui: <Row label="Strength"><Choice label="Strength" value={strength} onChange={setStrength} options={[["light", "Light"], ["balanced", "Balanced, 150 dpi"], ["strong", "Strong, 96 dpi"]]} /></Row>,
    },
    { id: "protect", label: "Protect with a Password", command: "security.set", args: protection.value, ok: protection.ok, ui: protection.ui },
  ]
  const shown = bates ? [...all].sort((a, b) => +(b.id === "bates") - +(a.id === "bates")) : all
  const steps = all.filter((s) => on.includes(s.id))
  const ok = files.count > 0 && (steps.length > 0 || format !== "pdf") && steps.every((s) => s.ok !== false)

  const run = async () => {
    const dir = await host.pickFolder("Save the New Files In")
    if (!dir) return
    setRunning(true)
    const r = await runJob<Outcome[]>("Batch", "batch.run", {
      files: files.args, dir, name, format,
      steps: steps.map((s) => ({ command: s.command, args: s.args })), options: { dpi },
    }, false)
    setRunning(false)
    if (!r) return
    const made = r.flatMap((o) => o.files)
    if (made.length) toast.success(`${plural(made.length, "file")} saved`, openAction(made[0]))
    if (r.some((o) => o.error || o.note || o.bates || o.redacted != null)) setResults(r)
    else close()
  }

  if (results) return <Results list={results} />
  return (
    <Modal title={bates ? "Bates Numbering Across Files" : "Batch Actions"} width={912} flush action="Run" disabled={!ok || running} onAction={() => void run()}
      cancel={running ? "Stop" : "Cancel"} onCancel={() => (running ? job && void call("job.cancel", { id: job.id }) : close())}
      extra={running ? (
        <div className="flex items-center gap-3">
          <Progress className="w-40" value={job?.total ? (job.done / job.total) * 100 : 0} aria-label="Progress" />
          <span className="text-muted-foreground text-xs/relaxed tabular-nums">{job?.total ? `File ${Math.min(job.done + 1, job.total)} of ${job.total}` : "Starting"}</span>
        </div>
      ) : <span className="text-muted-foreground min-w-0 truncate text-xs/relaxed">Your files stay as they are. New ones go in a folder you choose.</span>}>
      <fieldset disabled={running} className="grid relative h-[min(560px,calc(100vh-13.5rem))] overflow-clip grid-cols-2 border-y before:absolute before:inset-y-0 before:left-1/2 before:z-10 before:w-(--hair) before:bg-border">
        <ScrollArea>
          <Section title={files.count ? plural(files.count, "file") : "Files"}>{files.ui}</Section>
          <Section title="Save As">
            <Row label="Format"><GroupedChoice label="Format" value={format} onChange={setFormat} groups={GROUPS} /></Row>
            {(IMAGE.includes(format) || format === "pdf_image") && <Row label="Resolution"><NumberInput label="Resolution" unit="dpi" min={10} max={1200} step={10} value={dpi} onChange={setDpi} /></Row>}
            <Row label="File Name"><TextInput aria-label="File Name" value={name} onChange={(e) => setName(e.target.value)} /></Row>
            <FieldDescription>{"{name}"} is the original name{on.includes("bates") ? <>, {"{bates}"} the first number in the file</> : ""}. Existing files are never replaced.</FieldDescription>
          </Section>
        </ScrollArea>
        <ScrollArea>
          <Recipes list={prefs.recipes} current={recipe} ready={steps.length > 0 || format !== "pdf"} onPick={load} />
          <Section title="Do This to Every File">
            {shown.map((s) => (
              <div key={s.id} className="grid gap-3">
                <Check label={s.label} checked={on.includes(s.id)} onChange={(v) => setOn(v ? [...on, s.id] : on.filter((o) => o !== s.id))} />
                {on.includes(s.id) && s.ui && <FieldSet className="gap-3 rounded-md border p-3" data-step={s.id}>{s.ui}</FieldSet>}
              </div>
            ))}
          </Section>
        </ScrollArea>
      </fieldset>
    </Modal>
  )
}

function Recipes({ list, current, ready, onPick }: { list: Recipe[]; current: () => Omit<Recipe, "name">; ready: boolean; onPick: (r: Recipe) => void }) {
  const [at, setAt] = useState(-1)
  const [name, setName] = useState("")
  const known = list.findIndex((r) => r.name === name.trim())
  const save = () => {
    if (!ready || !name.trim()) return
    const mine = { name: name.trim(), ...current() }
    setPrefs({ recipes: known < 0 ? [...list, mine] : list.with(known, mine) })
    setAt(known < 0 ? list.length : known)
    toast.success(`Recipe ${known < 0 ? "saved" : "updated"}`, current().on.includes("protect") ? { description: "Its password is not saved. You type it each time." } : undefined)
  }
  const remove = () => {
    setPrefs({ recipes: list.filter((_, i) => i !== at) })
    setAt(-1)
  }
  return (
    <Section title="Recipe">
      <Row label="Saved Recipes">
        <Choice label="Saved Recipes" className="flex-1" value={at} disabled={!list.length} onChange={(i) => {
          setAt(i)
          setName(list[i]?.name ?? "")
          if (list[i]) onPick(list[i])
        }} options={[[-1, "None"], ...list.map((r, i) => [i, r.name] as const)]} />
        <IconButton type="button" icon={Trash2} label="Delete This Recipe" disabled={at < 0} onClick={remove} />
      </Row>
      <Row label="Name">
        <TextInput aria-label="Recipe Name" className="flex-1" placeholder="Name to Save As" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => {
          if (e.key !== "Enter") return
          e.preventDefault()
          save()
        }} />
        <IconButton type="button" icon={Save} label={known < 0 ? "Save Recipe" : "Update This Recipe"} disabled={!ready || !name.trim()} onClick={save} />
      </Row>
    </Section>
  )
}

function Results({ list }: { list: Outcome[] }) {
  const bad = list.filter((o) => o.error).length
  const numbered = list.some((o) => o.bates)
  const copy = () => attempt(async () => {
    await copyText(["File\tFirst\tLast", ...list.filter((o) => o.bates && !o.error).map((o) => [o.name, ...o.bates!].join("\t"))].join("\n"))
    toast.success("List copied")
  })
  return (
    <Modal title={bad ? `${plural(bad, "file")} could not be done` : "Done"} width={560} extra={numbered && <Button type="button" variant="outline" onClick={() => void copy()}>Copy the List of Numbers</Button>}>
      <ItemGroup className="gap-2">
        {list.map((o, i) => (
          <Item key={i} variant="outline" size="xs" role="listitem">
            <ItemMedia variant="icon">{o.error || o.note ? <TriangleAlert className={o.error ? "text-destructive" : undefined} /> : <Done />}</ItemMedia>
            <ItemContent className="min-w-0">
              <ItemTitle className="block w-full truncate">{o.name}</ItemTitle>
              {(o.error || o.note || o.redacted != null) && <ItemDescription className="line-clamp-none">{o.error ?? [o.redacted != null && (o.redacted ? `${plural(o.redacted, "match", "matches")} redacted.` : "Nothing to redact was found."), o.note].filter(Boolean).join(" ")}</ItemDescription>}
            </ItemContent>
            {o.bates && !o.error && <ItemActions><span className="text-muted-foreground text-xs tabular-nums">{o.bates[0] === o.bates[1] ? o.bates[0] : `${o.bates[0]} to ${o.bates[1]}`}</span></ItemActions>}
          </Item>
        ))}
      </ItemGroup>
    </Modal>
  )
}
