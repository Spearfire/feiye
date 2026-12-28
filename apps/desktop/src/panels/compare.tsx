import { ArrowLeftRight, ChevronDown, ChevronUp, FileText, FolderOpen, Replace } from "lucide-react"
import { useEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { Check, Choice, IconButton, Row, Section } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { Item } from "@/components/ui/item"
import { openBehind, PDF } from "@/lib/docs"
import { host } from "@/lib/host"
import { useStore, type Tab } from "@/lib/store"
import { cn, plural } from "@/lib/utils"
import { goToDifference, runCompare, TINT, useCompare, useComparison, type Difference } from "@/tools/compare"

const LIST = 200
const RECENT = 6

export function ComparePanel({ tab }: { tab: Tab }) {
  const pair = useComparison(tab)
  return pair ? <Differences tab={tab} pair={pair} /> : <Chooser tab={tab} />
}

/** One click on the other version is all it takes. */
function Chooser({ tab }: { tab: Tab }) {
  const tabs = useStore((s) => s.tabs)
  const recent = useStore((s) => s.recent)
  const others = tabs.filter((t) => t.id !== tab.id)
  const files = recent.filter((f) => !tabs.some((t) => t.doc.path === f.path)).slice(0, RECENT)
  const compare = async (path: string) => {
    const other = await openBehind(path)
    if (other === tab.id) toast.info("This is the document you are looking at", { description: "Choose the other version of it." })
    else if (other != null) await runCompare(other, tab.id)
  }
  const pick = async () => {
    const [path] = await host.pickOpen({ title: "Choose the Other Version", filters: PDF })
    if (path) await compare(path)
  }
  const entry = (key: string | number, name: string, title: string, run: () => unknown) => (
    <Button key={key} variant="ghost" title={title} className="-mx-2 justify-start gap-2 font-normal" onClick={() => void run()}>
      <FileText className="text-muted-foreground" /><span className="truncate">{name}</span>
    </Button>
  )
  return (
    <>
      <Section title="Compare With">
        <Button onClick={() => void pick()}><FolderOpen />Choose a File</Button>
        <FieldDescription>Pick the other version of this document. Both are shown side by side with every difference marked.</FieldDescription>
      </Section>
      {others.length > 0 && <Section title="Open Documents"><div className="grid">{others.map((t) => entry(t.id, t.doc.name, t.doc.path ?? t.doc.name, () => runCompare(t.id, tab.id)))}</div></Section>}
      {files.length > 0 && <Section title="Recent Files"><div className="grid">{files.map((f) => entry(f.path, f.name, f.path, () => compare(f.path)))}</div></Section>}
    </>
  )
}

function Differences({ tab, pair: { result, a, b } }: { tab: Tab; pair: NonNullable<ReturnType<typeof useComparison>> }) {
  const { by, only, current } = useCompare()
  const [more, setMore] = useState(LIST)
  const { list, pages } = result
  const stale = result.revisions[0] !== a.doc.revision || result.revisions[1] !== b.doc.revision
  const step = (dir: 1 | -1) => goToDifference((current + dir + list.length) % list.length)
  const shown = Math.max(more, current + 1)
  const chosen = useRef<HTMLButtonElement>(null)
  useEffect(() => void chosen.current?.scrollIntoView({ block: "nearest" }), [current, result])
  const name = (t: Tab) => <span className="truncate text-right text-xs/relaxed" title={t.doc.name}>{t.doc.name}</span>
  let last = -1
  return (
    <>
      <Section title="Versions">
        <Row label="Older"><div className="grid w-full">{name(a)}</div></Row>
        <Row label="Newer"><div className="grid w-full">{name(b)}</div></Row>
        <Row label="Look At"><Choice label="Compare By" value={by} onChange={(v) => void runCompare(a.id, b.id, v)} options={[["text", "Text"], ["visual", "Appearance"]]} /></Row>
        <div className="grid grid-cols-2 gap-1">
          <Button variant="outline" onClick={() => void runCompare(b.id, a.id)}><ArrowLeftRight />Swap</Button>
          <Button variant="outline" onClick={() => useCompare.setState({ result: null })}><Replace />Other File</Button>
        </div>
        {stale && (
          <>
            <FieldDescription>One of the documents has changed since.</FieldDescription>
            <Button onClick={() => void runCompare(a.id, b.id)}>Compare Again</Button>
          </>
        )}
      </Section>
      <Section title={list.length ? plural(list.length, "Difference") : "No Differences"} action={list.length > 0 && (
        <div className="-mr-2 flex items-center gap-1">
          <span className="text-muted-foreground text-xs tabular-nums" data-testid="difference">{(current + 1).toLocaleString()} of {list.length.toLocaleString()}</span>
          <IconButton icon={ChevronUp} label="Previous Difference" onClick={() => step(-1)} />
          <IconButton icon={ChevronDown} label="Next Difference" onClick={() => step(1)} />
        </div>
      )}>
        {!list.length && <FieldDescription>{by === "text" ? "The words are the same in both. Look at the appearance to compare pictures and layout too." : "Both look the same on every page."}</FieldDescription>}
        {list.length > 0 && (
          <>
            <Check label="Only Pages with Differences" checked={only} onChange={(only) => useCompare.setState({ only })} />
            <ul aria-label="Differences" className="-mx-2 grid gap-1">
              {list.slice(0, shown).map((d, i) => {
                const first = d.pair !== last
                last = d.pair
                const p = pages[d.pair]
                return (
                  <li key={i}>
                    {first && <h4 className="text-muted-foreground px-2 pt-2 pb-1 text-xs font-medium">{pageName(p.a, p.b)}</h4>}
                    <Item asChild size="xs" className={cn("hover:bg-muted flex-nowrap items-start border-0 px-2 py-1.5", i === current && "bg-background ring-border ring-1")}>
                      <button ref={i === current ? chosen : undefined} type="button" aria-current={i === current} onClick={() => goToDifference(i)}>
                        <span className="mt-1.5 size-2 shrink-0 rounded-full" style={{ background: TINT[d.kind] }} aria-hidden />
                        <Words d={d} />
                      </button>
                    </Item>
                  </li>
                )
              })}
              {list.length > shown && <li><Button variant="ghost" className="w-full" onClick={() => setMore(shown + LIST)}>Show More</Button></li>}
            </ul>
          </>
        )}
      </Section>
      {tab.doc.dirty && <Section><FieldDescription>Changes you have not saved are compared too.</FieldDescription></Section>}
    </>
  )
}
const pageName = (a?: number | null, b?: number | null) =>
  a != null && b != null && a !== b ? `Page ${a + 1}, Now ${b + 1}` : `Page ${(b ?? a ?? 0) + 1}`

/** What it was and what it is now. */
function Words({ d: { kind, change } }: { d: Difference }) {
  const what = { added: "Added", removed: "Removed", changed: "Changed" }[kind]
  if (!change) return <span className="min-w-0 text-left">Page {what}</span>
  if (!change.a_text && !change.b_text) return <span className="min-w-0 text-left">{what} Area</span>
  return (
    <span className="line-clamp-4 min-w-0 text-left leading-snug break-words">
      <span className="sr-only">{what}: </span>
      {change.a_text && <del className="text-muted-foreground">{change.a_text}</del>}
      {change.a_text && change.b_text && " "}
      {change.b_text && <ins className="no-underline">{change.b_text}</ins>}
    </span>
  )
}
