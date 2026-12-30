import { ScrollArea } from "@/components/ui/scroll-area"
import {
  ArrowUpRight, CalendarDays, CaseSensitive, Check as CheckIcon, Circle, CircleDot, Download, Highlighter, MessageSquare, MoreHorizontal, Paperclip, PenLine, Ruler, Signature, Square, Stamp, Strikethrough, Trash2,
  Type, Underline, Upload, X, type LucideIcon,
} from "lucide-react"
import { useEffect, useMemo, useRef, useState } from "react"
import { toast } from "sonner"
import { Choice, EmptyNote, IconButton, TextInput } from "@/components/parts"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Item, ItemContent, ItemMedia, ItemTitle } from "@/components/ui/item"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Textarea } from "@/components/ui/textarea"
import { countOf } from "@/lib/counts"
import { attempt, change, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { get, patchTab, set, useStore, type Tab } from "@/lib/store"
import type { Annot, AnnotKind } from "@/lib/types"
import { cn, formatDate, plural, stem } from "@/lib/utils"
import { reveal } from "@/viewer/api"
import { PanelFooter } from "./panel"

const KIND: Record<AnnotKind, [string, LucideIcon]> = {
  note: ["Note", MessageSquare], highlight: ["Highlight", Highlighter], underline: ["Underline", Underline], squiggly: ["Squiggly", Underline],
  strikeout: ["Strikethrough", Strikethrough], caret: ["Insertion", Type], replace: ["Replacement", Type], textbox: ["Text Box", Type],
  callout: ["Callout", Type], typewriter: ["Text", Type], ink: ["Drawing", PenLine], line: ["Line", ArrowUpRight], arrow: ["Arrow", ArrowUpRight],
  square: ["Rectangle", Square], circle: ["Oval", Circle], polygon: ["Polygon", Square], polyline: ["Connected Lines", ArrowUpRight],
  cloud: ["Cloud", Square], stamp: ["Stamp", Stamp], file: ["Attached File", Paperclip], redact: ["Redaction Mark", Square],
  distance: ["Distance", Ruler], perimeter: ["Perimeter", Ruler], area: ["Area", Ruler], angle: ["Angle", Ruler], other: ["Comment", MessageSquare],
}
const FILLED: Record<string, [string, LucideIcon]> = {
  "Check Mark": ["Check Mark", CheckIcon], "Cross Mark": ["Cross Mark", X], Dot: ["Dot", CircleDot], Date: ["Date", CalendarDays], Signature: ["Signature", Signature], Initials: ["Initials", Signature],
}
export const kindOf = (a: Annot): [string, LucideIcon] => (countOf(a) ? [countOf(a)!, CircleDot] : (FILLED[a.subject] ?? KIND[a.kind]))
const PAGE_TEXT: AnnotKind[] = ["textbox", "typewriter", "stamp"]
const REMARKS: AnnotKind[] = ["note", "caret", "replace", "callout"]
const written = (a: Annot, replies: Annot[]) =>
  REMARKS.includes(a.kind) || replies.length > 0 || (!!a.status && a.status !== "None") || (!PAGE_TEXT.includes(a.kind) && !!a.contents.trim() && a.contents !== a.measure?.label)
const STATUS = ["None", "Accepted", "Rejected", "Completed", "Cancelled"]

export function CommentsPanel({ tab }: { tab: Tab }) {
  const [filter, setFilter] = useState("")
  const [exact, setExact] = useState(false)
  const [sort, setSort] = useState<"page" | "date" | "author" | "kind">("page")
  const show = useStore((s) => s.prefs.comments)
  const all = tab.annots ?? []
  const threads = useMemo(() => {
    const fold = (s: string) => (exact ? s : s.toLowerCase())
    const q = fold(filter)
    const roots = all.filter((a) => !a.reply_to)
    const match = (a: Annot) => !q || [a.contents, a.author, a.subject, kindOf(a)[0], a.status].some((s) => s && fold(s).includes(q))
    const by: Record<typeof sort, (a: Annot, b: Annot) => number> = {
      page: (a, b) => a.page - b.page || b.rect[3] - a.rect[3],
      date: (a, b) => (b.modified ?? "").localeCompare(a.modified ?? ""),
      author: (a, b) => a.author.localeCompare(b.author),
      kind: (a, b) => a.kind.localeCompare(b.kind),
    }
    const wanted = (t: { root: Annot; replies: Annot[] }) => show === "all" || written(t.root, t.replies) || tab.selected.includes(t.root.id)
    return roots.map((r) => ({ root: r, replies: all.filter((a) => a.reply_to === r.id) })).filter((t) => wanted(t) && (match(t.root) || t.replies.some(match))).sort((a, b) => by[sort](a.root, b.root))
  }, [all, filter, exact, sort, show, tab.selected])

  const exportTo = async (format: string, ext: string, summary: boolean) => {
    const path = await host.pickSave({ title: summary ? "Save Comment Summary" : "Export Comments", name: `${stem(tab.doc.name)} comments.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] })
    if (path && (await attempt(async () => (await call(summary ? "annot.summary" : "annot.export", { doc: tab.id, path, format, ...(summary && { sort }) }), true)))) toast.success("Comments exported")
  }
  const importFrom = async () => {
    const [path] = await host.pickOpen({ title: "Import Comments", filters: [{ name: "Comment Files", extensions: ["xfdf", "fdf"] }] })
    if (!path) return
    const n = await change<number>("annot.import", { path })
    if (n != null) toast.success(`${plural(n, "comment")} imported`)
  }
  return (
    <>
      <div className="grid grid-cols-2 gap-x-1 gap-y-2 border-b p-4">
        <Tabs value={show} onValueChange={(v) => setPrefs({ comments: v as typeof show })} className="col-span-2">
          <TabsList aria-label="Show" className="grid w-full grid-cols-2 gap-1"><TabsTrigger value="written">Comments</TabsTrigger><TabsTrigger value="all">All Markup</TabsTrigger></TabsList>
        </Tabs>
        <div className="flex min-w-0 gap-1">
          <TextInput placeholder="Filter" aria-label="Filter Comments" value={filter} onChange={(e) => setFilter(e.target.value)} />
          <IconButton icon={CaseSensitive} label="Match Case" pressed={exact} onClick={() => setExact(!exact)} />
        </div>
        <Choice label="Sort By" value={sort} onChange={setSort} options={[["page", "By Page"], ["date", "By Date"], ["author", "By Author"], ["kind", "By Type"]]} />
      </div>
      <ScrollArea className="flex-1" data-testid="comments"><div className="p-1">
        {!all.length && <EmptyNote>No comments yet. Pick a tool on the right, or select text to highlight it.</EmptyNote>}
        {all.length > 0 && !threads.length && <EmptyNote>{filter ? "Nothing matches the filter." : "No written comments. Highlights, drawings and other marks are under All Markup."}</EmptyNote>}
        {threads.map(({ root, replies }) => <Thread key={root.id} tab={tab} root={root} replies={replies} open={tab.selected.includes(root.id)} />)}
      </div></ScrollArea>
      <PanelFooter>
        <Button variant="outline" className="flex-1" onClick={() => void importFrom()}><Upload />Import</Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild><Button variant="outline" className="flex-1" disabled={!all.length}><Download />Export</Button></DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-56">
            <DropdownMenuItem onSelect={() => void exportTo("xfdf", "xfdf", false)}>Comments (XFDF)</DropdownMenuItem>
            <DropdownMenuItem onSelect={() => void exportTo("fdf", "fdf", false)}>Comments (FDF)</DropdownMenuItem>
            <DropdownMenuSeparator />
            {["pdf", "html", "txt", "csv"].map((f) => <DropdownMenuItem key={f} onSelect={() => void exportTo(f, f, true)}>Summary ({f.toUpperCase()})</DropdownMenuItem>)}
          </DropdownMenuContent>
        </DropdownMenu>
      </PanelFooter>
    </>
  )
}

function Thread({ tab, root, replies, open }: { tab: Tab; root: Annot; replies: Annot[]; open: boolean }) {
  const [label, Icon] = kindOf(root)
  const [reply, setReply] = useState("")
  const ref = useRef<HTMLElement>(null)
  useEffect(() => {
    if (open) ref.current?.scrollIntoView({ block: "nearest" })
  }, [open])
  const select = () => {
    patchTab(tab.id, { selected: [root.id], selection: null })
    set({ tool: "select" })
    reveal(root.page, root.rect)
  }
  const send = async () => {
    const contents = reply.trim()
    if (!contents) return
    setReply("")
    await change("annot.reply", { id: root.id, contents, author: get().prefs.author })
  }
  return (
    <article ref={ref} className={cn("group rounded-md", open && "bg-background ring-border ring-1")}>
      <div className="relative">
        <Item asChild size="xs" className="flex-nowrap items-start border-0 pr-9">
        <button onClick={select} aria-label={`${label} on page ${root.page + 1}`}>
          <ItemMedia variant="icon"><Icon style={{ color: root.color ?? undefined }} /></ItemMedia>
          <ItemContent className="min-w-0 text-left">
            <ItemTitle className="max-w-full">
              <span className="truncate">{root.author || label}</span>
              {root.status && root.status !== "None" && <Badge variant="secondary">{root.status}</Badge>}
            </ItemTitle>
            <span className="text-muted-foreground truncate" title={formatDate(root.modified)}>{root.author ? `${label}, ` : ""}Page {root.page + 1}{root.measure?.label ? `, ${root.measure.label}` : ""}{root.modified ? `, ${formatDate(root.modified, false)}` : ""}</span>
            {!open && root.contents && <span className="line-clamp-3 break-words whitespace-pre-wrap">{root.contents}</span>}
          </ItemContent>
        </button>
        </Item>
        <DropdownMenu>
          <DropdownMenuTrigger asChild><Button variant="ghost" size="icon-xs" aria-label="Comment Actions" className="absolute top-2 right-2 opacity-0 group-hover:opacity-100 data-[state=open]:opacity-100"><MoreHorizontal /></Button></DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-44">
            {STATUS.map((s) => (
              <DropdownMenuItem key={s} onSelect={() => void change("annot.status", { id: root.id, state: s, author: get().prefs.author })}>
                <CheckIcon className={cn((root.status ?? "None") !== s && "opacity-0")} />{s === "None" ? "No Status" : s}
              </DropdownMenuItem>
            ))}
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={() => void change("annot.update", { id: root.id, patch: { locked: !root.locked } })}>{root.locked ? "Unlock" : "Lock"}</DropdownMenuItem>
            {root.kind === "file" && (
              <DropdownMenuItem onSelect={async () => {
                const path = await host.pickSave({ title: "Save Attached File", name: root.file_name ?? "attachment" })
                if (path) await attempt(() => call("annot.save_attachment", { doc: tab.id, id: root.id, path }))
              }}>Save File…</DropdownMenuItem>
            )}
            <DropdownMenuItem variant="destructive" disabled={root.locked} onSelect={() => void change("annot.delete", { ids: [root.id] })}><Trash2 />Delete</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {open && (
        <div className="grid gap-2 px-3 pb-3">
          <NoteBox key={root.id + root.contents} a={root} />
          {replies.map((r) => (
            <div key={r.id} className="grid gap-1 border-l-2 pl-3">
              <span className="flex items-center gap-1 text-xs font-medium">
                <span className="truncate">{r.author || "Reply"}</span>
                <span className="text-muted-foreground flex-1 truncate font-normal">{formatDate(r.modified)}</span>
                <IconButton icon={Trash2} label="Delete Reply" onClick={() => void change("annot.delete", { ids: [r.id] })} />
              </span>
              <ReplyText key={r.contents} r={r} />
            </div>
          ))}
          <div className="flex gap-2">
            <TextInput placeholder="Reply" aria-label="Reply" value={reply} onChange={(e) => setReply(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void send()} />
            <Button variant="outline" className="w-words" disabled={!reply.trim()} onClick={() => void send()}>Send</Button>
          </div>
        </div>
      )}
    </article>
  )
}
function NoteBox({ a }: { a: Annot }) {
  const [text, setText] = useState(a.contents)
  return (
    <Textarea dir="auto" data-interactive aria-label="Comment" placeholder="Add a Comment" className="min-h-16" autoFocus={a.kind === "note" && !a.contents} disabled={a.locked || !a.editable}
      value={text} onChange={(e) => setText(e.target.value)} onBlur={() => text !== a.contents && void change("annot.update", { id: a.id, patch: { contents: text } })}
      onKeyDown={(e) => (e.key === "Escape" || (e.key === "Enter" && e.ctrlKey)) && e.currentTarget.blur()} />
  )
}
function ReplyText({ r }: { r: Annot }) {
  const [text, setText] = useState<string | null>(null)
  if (text == null)
    return <button className="text-left text-xs/relaxed break-words whitespace-pre-wrap" title="Edit Reply" onClick={() => setText(r.contents)}>{r.contents}</button>
  return (
    <Textarea dir="auto" data-interactive aria-label="Edit Reply" autoFocus className="min-h-12" value={text} onChange={(e) => setText(e.target.value)}
      onBlur={() => (text.trim() && text !== r.contents ? void change("annot.update", { id: r.id, patch: { contents: text } }) : setText(null))}
      onKeyDown={(e) => {
        if (e.key === "Escape") setText(null)
        if (e.key === "Enter" && e.ctrlKey) e.currentTarget.blur()
      }} />
  )
}
