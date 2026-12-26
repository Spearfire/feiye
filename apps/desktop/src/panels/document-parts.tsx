import { CircleCheck, CircleHelp, CircleX, Download, Eye, EyeOff, Lock, Paperclip, Plus, Trash2 } from "lucide-react"
import { useEffect, useState } from "react"
import { EmptyNote, IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { attempt, change, confirm } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { set, type Tab } from "@/lib/store"
import type { Attachment, Layer, Signature } from "@/lib/types"
import { cn, formatBytes, formatDate } from "@/lib/utils"
import { reveal } from "@/viewer/api"
import { PanelFooter } from "./outline"

/** Loads a list that depends on the current revision. */
export function useDocData<T>(tab: Tab, command: string): T | null {
  const [data, setData] = useState<T | null>(null)
  useEffect(() => {
    let live = true
    void attempt(() => call<T>(command, { doc: tab.id })).then((d) => live && setData(d ?? null))
    return () => {
      live = false
    }
  }, [tab.id, tab.doc.revision, command])
  return data
}

export function AttachmentsPanel({ tab }: { tab: Tab }) {
  const list = useDocData<Attachment[]>(tab, "attach.list")
  return (
    <>
      <ul className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {list?.length === 0 && <EmptyNote>No files are attached to this document.</EmptyNote>}
        {list?.map((a) => (
          <li key={a.id} className="group hover:bg-accent flex h-12 items-center gap-2.5 rounded-md pr-1 pl-2.5">
            <Paperclip className="text-muted-foreground size-4 shrink-0" />
            <div className="grid min-w-0 flex-1">
              <span className="truncate text-[13px] font-medium" title={a.name}>{a.name}</span>
              <span className="text-muted-foreground truncate text-xs">{formatBytes(a.size)}{a.description && `, ${a.description}`}</span>
            </div>
            <IconButton icon={Download} label="Save" onClick={async () => {
              const path = await host.pickSave({ title: "Save attachment", name: a.name })
              if (path) await attempt(() => call("attach.save", { doc: tab.id, id: a.id, path }))
            }} />
            <IconButton icon={Trash2} label="Remove" onClick={() => void change("attach.delete", { id: a.id })} />
          </li>
        ))}
      </ul>
      <PanelFooter>
        <Button variant="outline" size="sm" className="w-full" onClick={async () => {
          const paths = await host.pickOpen({ title: "Attach files", multiple: true })
          for (const path of paths) await change("attach.add", { path })
        }}><Plus />Attach a file</Button>
      </PanelFooter>
    </>
  )
}

export function LayersPanel({ tab }: { tab: Tab }) {
  const list = useDocData<Layer[]>(tab, "layer.list")
  return (
    <ul className="min-h-0 flex-1 overflow-y-auto p-1.5">
      {list?.length === 0 && <EmptyNote>This document has no layers.</EmptyNote>}
      {list?.map((l) => (
        <li key={l.id}>
          <button disabled={l.locked} aria-pressed={l.visible} onClick={() => void change("layer.set", { id: l.id, visible: !l.visible })}
            className="hover:bg-accent flex h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-[13px] disabled:opacity-60">
            {l.visible ? <Eye className="size-4" /> : <EyeOff className="text-muted-foreground size-4" />}
            <span className={cn("flex-1 truncate", !l.visible && "text-muted-foreground")}>{l.name}</span>
            {l.locked && <Lock className="size-3.5" />}
          </button>
        </li>
      ))}
    </ul>
  )
}

const LOOK = {
  valid: [CircleCheck, "text-green-600 dark:text-green-400", "Signature is valid"],
  unknown: [CircleHelp, "text-amber-600 dark:text-amber-400", "Signer could not be verified"],
  invalid: [CircleX, "text-destructive", "Signature is not valid"],
} as const
export function SignaturesPanel({ tab }: { tab: Tab }) {
  const list = useDocData<Signature[]>(tab, "sign.list")
  return (
    <>
      <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {list?.length === 0 && <EmptyNote>This document has not been signed.</EmptyNote>}
        {list?.map((s) => {
          const [Icon, color, title] = LOOK[s.status]
          return (
            <details key={s.field} className="group rounded-md px-2.5 py-2 open:bg-accent">
              <summary className="flex list-none gap-2.5 outline-none focus-visible:underline" onClick={() => s.page != null && s.rect && reveal(s.page, s.rect)}>
                <Icon className={cn("mt-0.5 size-4 shrink-0", color)} />
                <span className="grid gap-0.5">
                  <span className="text-[13px] font-medium">{s.signer}</span>
                  <span className="text-muted-foreground text-xs">{title}{s.certified ? ", certified" : ""}</span>
                </span>
              </summary>
              <dl className="mt-2 grid gap-1.5 pl-6.5 text-xs [&_dd]:break-words [&_dt]:text-muted-foreground">
                <p>{s.message}</p>
                {s.changes.map((c) => <p key={c} className="text-amber-700 dark:text-amber-400">{c}</p>)}
                {([
                  ["Signed", `${formatDate(s.time)}${s.time_source === "claimed" ? " (signer's clock)" : " (timestamped)"}`],
                  ["Reason", s.reason], ["Location", s.location], ["Issued by", s.issuer], ["Email", s.email], ["Algorithm", s.algorithm],
                ] as const).map(([k, v]) => v && <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}
                {s.chain.length > 0 && <div><dt>Certificate</dt>{s.chain.map((c) => <dd key={c.subject + c.from}>{c.subject}, valid {formatDate(c.from)} to {formatDate(c.to)}</dd>)}</div>}
                <Button variant="outline" size="sm" className="mt-1" onClick={async () => {
                  if (await confirm("Clear this signature?", "The signature is removed from the document. You can undo this.", "Clear signature", true)) await change("sign.clear", { field: s.field })
                }}>Clear signature</Button>
              </dl>
            </details>
          )
        })}
      </div>
      <PanelFooter><Button variant="outline" size="sm" className="w-full" onClick={() => set({ dialog: { kind: "sign" } })}>Sign with a certificate</Button></PanelFooter>
    </>
  )
}
