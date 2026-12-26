import {
  ArrowUpRight, Check as CheckIcon, Circle, Download, Highlighter, MessageSquare, MoreHorizontal, Paperclip, PenLine, Ruler, Square, Stamp, Strikethrough, Trash2,
  Type, Underline, Upload, type LucideIcon,
} from "lucide-react"
import { useEffect, useMemo, useRef, useState } from "react"
import { toast } from "sonner"
import { Choice, EmptyNote, TextInput } from "@/components/parts"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Textarea } from "@/components/ui/textarea"
import { attempt, change } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { get, patchTab, set, type Tab } from "@/lib/store"
import type { Annot, AnnotKind } from "@/lib/types"
import { cn, formatDate, plural } from "@/lib/utils"
import { reveal } from "@/viewer/api"
import { PanelFooter } from "./outline"

export const KIND: Record<AnnotKind, [string, LucideIcon]> = {
  note: ["Note", MessageSquare], highlight: ["Highlight", Highlighter], underline: ["Underline", Underline], squiggly: ["Squiggly", Underline],
  strikeout: ["Strikethrough", Strikethrough], caret: ["Insertion", Type], replace: ["Replacement", Type], textbox: ["Text box", Type],
  callout: ["Callout", Type], typewriter: ["Text", Type], ink: ["Drawing", PenLine], line: ["Line", ArrowUpRight], arrow: ["Arrow", ArrowUpRight],
  square: ["Rectangle", Square], circle: ["Oval", Circle], polygon: ["Polygon", Square], polyline: ["Connected lines", ArrowUpRight],
  cloud: ["Cloud", Square], stamp: ["Stamp", Stamp], file: ["Attached file", Paperclip], redact: ["Redaction mark", Square],
  distance: ["Distance", Ruler], perimeter: ["Perimeter", Ruler], area: ["Area", Ruler], other: ["Comment", MessageSquare],
}
const STATUS = ["None", "Accepted", "Rejected", "Completed", "Cancelled"]

export function CommentsPanel({ tab }: { tab: Tab }) {
  const [filter, setFilter] = useState("")
  const [sort, setSort] = useState<"page" | "date" | "author" | "kind">("page")
  const all = tab.annots ?? []
  const threads = useMemo(() => {
    const q = filter.toLowerCase()
    const roots = all.filter((a) => !a.reply_to)
    const match = (a: Annot) => !q || [a.contents, a.author, a.subject, KIND[a.kind][0], a.status].some((s) => s?.toLowerCase().includes(q))
    const by: Record<typeof sort, (a: Annot, b: Annot) => number> = {
      page: (a, b) => a.page - b.page || b.rect[3] - a.rect[3],
      date: (a, b) => (b.modified ?? "").localeCompare(a.modified ?? ""),
      author: (a, b) => a.author.localeCompare(b.author),
      kind: (a, b) => a.kind.localeCompare(b.kind),
    }
    return roots.map((r) => ({ root: r, replies: all.filter((a) => a.reply_to === r.id) })).filter((t) => match(t.root) || t.replies.some(match)).sort((a, b) => by[sort](a.root, b.root))
  }, [all, filter, sort])

  const exportTo = async (format: string, ext: string, summary: boolean) => {
    const path = await host.pickSave({ title: summary ? "Save comment summary" : "Export comments", name: `${tab.doc.name.replace(/\.pdf$/i, "")} comments.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] })
    if (path && (await attempt(async () => (await call(summary ? "annot.summary" : "annot.export", { doc: tab.id, path, format, ...(summary && { sort }) }), true)))) toast.success("Comments exported")
  }
  const importFrom = async () => {
    const [path] = await host.pickOpen({ title: "Import comments", filters: [{ name: "Comment files", extensions: ["xfdf", "fdf"] }] })
    if (!path) return
    const n = await change<number>("annot.import", { path })
    if (n != null) toast.success(`${plural(n, "comment")} imported`)
  }
  return (
    <>
      <div className="grid grid-cols-[1fr_6.5rem] gap-2 border-b p-3">
        <TextInput placeholder="Filter" aria-label="Filter comments" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <Choice label="Sort by" value={sort} onChange={setSort} options={[["page", "By page"], ["date", "By date"], ["author", "By author"], ["kind", "By type"]]} />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-1.5" data-testid="comments">
        {!all.length && <EmptyNote>No comments yet. Pick a tool on the right, or select text to highlight it.</EmptyNote>}
        {all.length > 0 && !threads.length && <EmptyNote>No comments match.</EmptyNote>}
        {threads.map(({ root, replies }) => <Thread key={root.id} tab={tab} root={root} replies={replies} open={tab.selected.includes(root.id)} />)}
      </div>
      <PanelFooter>
        <Button variant="outline" size="sm" className="flex-1" onClick={() => void importFrom()}><Upload />Import</Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild><Button variant="outline" size="sm" className="flex-1" disabled={!all.length}><Download />Export</Button></DropdownMenuTrigger>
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
  const [label, Icon] = KIND[root.kind]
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
    <article ref={ref} className={cn("group rounded-md border border-transparent px-2.5 py-2", open ? "bg-accent border-border" : "hover:bg-accent/60")}>
      <div className="flex items-start gap-2.5">
        <button onClick={select} className="flex min-w-0 flex-1 items-start gap-2.5 text-left outline-none" aria-label={`${label} on page ${root.page + 1}`}>
          <span className="mt-0.5 grid size-5 shrink-0 place-items-center rounded" style={{ background: `color-mix(in oklch, ${root.color ?? "#94a3b8"} 30%, transparent)` }}><Icon className="size-3" /></span>
          <span className="grid min-w-0 flex-1 gap-0.5">
            <span className="flex items-center gap-1.5 text-[13px] font-medium">
              <span className="truncate">{root.author || label}</span>
              {root.status && root.status !== "None" && <Badge variant="secondary" className="h-4 px-1 text-[10px]">{root.status}</Badge>}
            </span>
            <span className="text-muted-foreground truncate text-xs">{root.author ? `${label}, ` : ""}page {root.page + 1}{root.measure?.label ? `, ${root.measure.label}` : ""}{root.modified ? `, ${formatDate(root.modified)}` : ""}</span>
            {!open && root.contents && <span className="line-clamp-3 text-[13px] break-words whitespace-pre-wrap">{root.contents}</span>}
          </span>
        </button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild><Button variant="ghost" size="icon-xs" aria-label="Comment actions" className="opacity-0 group-hover:opacity-100 data-[state=open]:opacity-100"><MoreHorizontal /></Button></DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-44">
            {STATUS.map((s) => (
              <DropdownMenuItem key={s} onSelect={() => void change("annot.status", { id: root.id, state: s, author: get().prefs.author })}>
                <CheckIcon className={cn((root.status ?? "None") !== s && "opacity-0")} />{s === "None" ? "No status" : s}
              </DropdownMenuItem>
            ))}
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={() => void change("annot.update", { id: root.id, patch: { locked: !root.locked } })}>{root.locked ? "Unlock" : "Lock"}</DropdownMenuItem>
            {root.kind === "file" && (
              <DropdownMenuItem onSelect={async () => {
                const path = await host.pickSave({ title: "Save attached file", name: root.file_name ?? "attachment" })
                if (path) await attempt(() => call("annot.save_attachment", { doc: tab.id, id: root.id, path }))
              }}>Save file…</DropdownMenuItem>
            )}
            <DropdownMenuItem variant="destructive" disabled={root.locked} onSelect={() => void change("annot.delete", { ids: [root.id] })}><Trash2 />Delete</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {open && (
        <div className="mt-2 grid gap-2">
          <NoteBox key={root.id + root.contents} a={root} />
          {replies.map((r) => (
            <div key={r.id} className="border-primary/40 grid gap-0.5 border-l-2 pl-2.5">
              <span className="text-xs font-medium">{r.author || "Reply"} <span className="text-muted-foreground font-normal">{formatDate(r.modified)}</span></span>
              <span className="text-[13px] break-words whitespace-pre-wrap">{r.contents}</span>
            </div>
          ))}
          <div className="flex gap-1.5">
            <TextInput placeholder="Reply" aria-label="Reply" value={reply} onChange={(e) => setReply(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void send()} />
            <Button size="sm" variant="outline" disabled={!reply.trim()} onClick={() => void send()}>Send</Button>
          </div>
        </div>
      )}
    </article>
  )
}
function NoteBox({ a }: { a: Annot }) {
  const [text, setText] = useState(a.contents)
  return (
    <Textarea aria-label="Comment" placeholder="Add a comment" className="bg-background min-h-16 text-[13px] md:text-[13px]" autoFocus={a.kind === "note" && !a.contents} disabled={a.locked || !a.editable}
      value={text} onChange={(e) => setText(e.target.value)} onBlur={() => text !== a.contents && void change("annot.update", { id: a.id, patch: { contents: text } })}
      onKeyDown={(e) => e.key === "Enter" && e.ctrlKey && e.currentTarget.blur()} />
  )
}
