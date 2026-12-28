import { ScrollArea } from "@/components/ui/scroll-area"
import { Check as Done, FileText, Plus, TriangleAlert, X } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { Check, Choice, GroupedChoice, IconButton, NumberInput, Row, Section, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription, FieldSet } from "@/components/ui/field"
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { Progress } from "@/components/ui/progress"
import { attempt, PDF, probe, runJob } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { get, useStore, type Tab } from "@/lib/store"
import { fileName, plural } from "@/lib/utils"
import { useDecor } from "./content-dialogs"
import { GROUPS, IMAGE, openAction, useOcrLanguage, type Format } from "./document-dialogs"
import { close, Modal } from "./modal"
import { useProtection } from "./protection"

interface Input { doc?: number; path?: string; password?: string; name: string; count: number }
interface Outcome { name: string; files: string[]; bates: [string, string] | null; note: string | null; error: string | null }
type StepId = "header_footer" | "watermark" | "background" | "bates" | "ocr" | "flatten" | "sanitize" | "reduce" | "protect"

/** The same steps on many files, left what goes in, right what happens to it. */
export function BatchDialog({ bates }: { bates?: boolean }) {
  const { tabs, active } = get()
  const fromTab = (t: Tab): Input => ({ doc: t.id, name: t.doc.name, count: t.doc.page_count })
  const [files, setFiles] = useState<Input[]>(tabs.filter((t) => t.id === active).map(fromTab))
  const [on, setOn] = useState<StepId[]>(bates ? ["bates"] : [])
  const [format, setFormat] = useState<Format>("pdf")
  const [dpi, setDpi] = useState(150)
  const [name, setName] = useState("{name}")
  const [strength, setStrength] = useState<"light" | "balanced" | "strong">("balanced")
  const ocr = useOcrLanguage(on.includes("ocr"))
  const [results, setResults] = useState<Outcome[] | null>(null)
  const [running, setRunning] = useState(false)
  const job = useStore((s) => s.jobs.find((j) => j.label === "Batch"))
  const decor = { header_footer: useDecor("header_footer"), watermark: useDecor("watermark"), background: useDecor("background"), bates: useDecor("bates") }
  const protection = useProtection()
  const others = tabs.filter((t) => !files.some((f) => f.doc === t.id || (f.path && f.path === t.doc.path)))

  const add = async () => {
    const more = await host.pickOpen({ title: "Add Files", multiple: true, filters: PDF })
    for (const path of more) {
      const found = await probe(path)
      if (found) setFiles((l) => (l.some((f) => f.path === path) ? l : [...l, { path, password: found.password, name: fileName(path), count: found.page_count }]))
    }
  }

  // In the order they happen: what is recognized or stamped comes before what shrinks and locks.
  const all: { id: StepId; label: string; command: string; args?: object; ok?: boolean; ui?: React.ReactNode }[] = [
    ...(["header_footer", "watermark", "background", "bates"] as const).map((id) => ({ id, label: decor[id].title, command: `decor.${id}`, args: decor[id].args, ok: decor[id].ok, ui: decor[id].ui })),
    { id: "ocr", label: "Recognize Text in Scans", command: "ocr.run", args: { language: ocr.language, skip_text_pages: true }, ok: !!ocr.language, ui: ocr.ui },
    { id: "flatten", label: "Make Comments and Fields Permanent", command: "annot.flatten", args: { forms: true } },
    { id: "sanitize", label: "Remove Hidden Information", command: "sanitize.apply" },
    {
      id: "reduce", label: "Reduce File Size", command: "optimize.run", args: { preset: strength },
      ui: <Row label="Strength"><Choice label="Strength" value={strength} onChange={setStrength} options={[["light", "Light"], ["balanced", "Balanced, 150 dpi"], ["strong", "Strong, 96 dpi"]]} /></Row>,
    },
    { id: "protect", label: "Protect with a Password", command: "security.set", args: protection.value, ok: protection.ok, ui: protection.ui },
  ]
  // What the dialog was opened for stands first.
  const shown = bates ? [...all].sort((a, b) => +(b.id === "bates") - +(a.id === "bates")) : all
  const steps = all.filter((s) => on.includes(s.id))
  const ok = files.length > 0 && (steps.length > 0 || format !== "pdf") && steps.every((s) => s.ok !== false)

  const run = async () => {
    const dir = await host.pickFolder("Save the New Files In")
    if (!dir) return
    setRunning(true)
    const r = await runJob<Outcome[]>("Batch", "batch.run", {
      files: files.map(({ doc, path, password }) => ({ doc, path, password })), dir, name, format,
      steps: steps.map((s) => ({ command: s.command, args: s.args })), options: { dpi },
    }, false)
    setRunning(false)
    if (!r) return
    const made = r.flatMap((o) => o.files)
    if (made.length) toast.success(`${plural(made.length, "file")} saved`, openAction(made[0]))
    // Numbers given out are worth writing down, and so is anything that went wrong.
    if (r.some((o) => o.error || o.note || o.bates)) setResults(r)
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
          <Section title={files.length ? plural(files.length, "file") : "Files"}>
            {files.length > 0 && (
              <ItemGroup className="gap-2">
                {files.map((f, i) => (
                  <Item key={f.doc ?? f.path} variant="outline" size="xs" role="listitem">
                    <ItemMedia variant="icon"><FileText /></ItemMedia>
                    <ItemContent className="min-w-0"><ItemTitle className="block w-full truncate" title={f.path ?? f.name}>{f.name}</ItemTitle></ItemContent>
                    <ItemActions className="gap-1">
                      <span className="text-muted-foreground text-xs tabular-nums">{plural(f.count, "page")}</span>
                      <IconButton type="button" icon={X} label="Leave Out" onClick={() => setFiles(files.filter((_, k) => k !== i))} />
                    </ItemActions>
                  </Item>
                ))}
              </ItemGroup>
            )}
            <div className="grid w-[round(down,100%,calc(2*var(--dot)))] auto-cols-fr grid-flow-col gap-2">
              <Button type="button" variant="outline" onClick={() => void add()}><Plus />Add Files</Button>
              {others.length > 0 && <Button type="button" variant="outline" onClick={() => setFiles([...files, ...others.map(fromTab)])}><Plus />Add Open Documents</Button>}
            </div>
          </Section>
          <Section title="Save As">
            <Row label="Format"><GroupedChoice label="Format" value={format} onChange={setFormat} groups={GROUPS} /></Row>
            {(IMAGE.includes(format) || format === "pdf_image") && <Row label="Resolution"><NumberInput label="Resolution" unit="dpi" min={10} max={1200} step={10} value={dpi} onChange={setDpi} /></Row>}
            <Row label="File Name"><TextInput aria-label="File Name" value={name} onChange={(e) => setName(e.target.value)} /></Row>
            <FieldDescription>{"{name}"} is the original name{on.includes("bates") ? <>, {"{bates}"} the first number in the file</> : ""}. Existing files are never replaced.</FieldDescription>
          </Section>
        </ScrollArea>
        <ScrollArea>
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

function Results({ list }: { list: Outcome[] }) {
  const bad = list.filter((o) => o.error).length
  const numbered = list.some((o) => o.bates)
  const copy = () => attempt(async () => {
    await navigator.clipboard.writeText(["File\tFirst\tLast", ...list.filter((o) => o.bates && !o.error).map((o) => [o.name, ...o.bates!].join("\t"))].join("\n"))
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
              {(o.error ?? o.note) && <ItemDescription className="line-clamp-none">{o.error ?? o.note}</ItemDescription>}
            </ItemContent>
            {o.bates && !o.error && <ItemActions><span className="text-muted-foreground text-xs tabular-nums">{o.bates[0] === o.bates[1] ? o.bates[0] : `${o.bates[0]} to ${o.bates[1]}`}</span></ItemActions>}
          </Item>
        ))}
      </ItemGroup>
    </Modal>
  )
}
