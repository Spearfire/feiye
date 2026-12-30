import { ScrollArea } from "@/components/ui/scroll-area"
import { CircleCheck, CircleHelp, CircleX, Download, Eye, EyeOff, Lock, Paperclip, Plus, Trash2 } from "lucide-react"
import { useEffect, useState } from "react"
import { EmptyNote, IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { attempt, change, confirm } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { set, type Tab } from "@/lib/store"
import type { Attachment, Layer, Signature } from "@/lib/types"
import { cn, formatBytes, formatDate } from "@/lib/utils"
import { reveal } from "@/viewer/api"
import { PanelFooter } from "./panel"

export function useDocData<T>(tab: Tab, command: string): T | null {
  const [data, setData] = useState<T | null>(null)
  useEffect(() => {
    let live = true
    void attempt(() => call<T>(command, { doc: tab.id })).then((d) => live && setData(d ?? null))
    return () => {
      live = false
    }
  }, [tab.id, tab.doc.revision, tab.doc.dirty, JSON.stringify(tab.doc.security), command])
  return data
}

export function AttachmentsPanel({ tab }: { tab: Tab }) {
  const list = useDocData<Attachment[]>(tab, "attach.list")
  return (
    <>
      <ScrollArea className="flex-1"><ItemGroup className="gap-0! p-1">
        {list?.length === 0 && <div className="flex-none"><EmptyNote>No files are attached to this document.</EmptyNote></div>}
        {list?.map((a) => (
          <Item key={a.id} size="xs" className="flex-nowrap border-0">
            <ItemMedia variant="icon"><Paperclip /></ItemMedia>
            <ItemContent className="min-w-0">
              <ItemTitle className="block max-w-full truncate" title={a.name}>{a.name}</ItemTitle>
              <ItemDescription className="line-clamp-1">{formatBytes(a.size)}{a.description && `, ${a.description}`}</ItemDescription>
            </ItemContent>
            <ItemActions className="gap-0">
              <IconButton icon={Download} label="Save" onClick={async () => {
              const path = await host.pickSave({ title: "Save Attachment", name: a.name })
              if (path) await attempt(() => call("attach.save", { doc: tab.id, id: a.id, path }))
            }} />
            <IconButton icon={Trash2} label="Remove" onClick={() => void change("attach.delete", { id: a.id })} />
            </ItemActions>
          </Item>
        ))}
      </ItemGroup></ScrollArea>
      <PanelFooter>
        <Button variant="outline" className="w-full" onClick={async () => {
          const paths = await host.pickOpen({ title: "Attach Files", multiple: true })
          for (const path of paths) await change("attach.add", { path })
        }}><Plus />Attach a File</Button>
      </PanelFooter>
    </>
  )
}

export function LayersPanel({ tab }: { tab: Tab }) {
  const list = useDocData<Layer[]>(tab, "layer.list")
  return (
    <ScrollArea className="flex-1"><ul className="p-2">
      {list?.length === 0 && <EmptyNote>This document has no layers.</EmptyNote>}
      {list?.map((l) => (
        <li key={l.id}>
          <Button variant="ghost" disabled={l.locked} aria-pressed={l.visible} className="w-full justify-start gap-2 font-normal" onClick={() => void change("layer.set", { id: l.id, visible: !l.visible })}>
            {l.visible ? <Eye /> : <EyeOff className="text-muted-foreground" />}
            <span className={cn("min-w-0 flex-1 truncate text-left", !l.visible && "text-muted-foreground")}>{l.name}</span>
            {l.locked && <Lock />}
          </Button>
        </li>
      ))}
    </ul></ScrollArea>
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
      <ScrollArea className="flex-1"><div className="p-1">
        {list?.length === 0 && <EmptyNote>This document has not been signed.</EmptyNote>}
        {list?.map((s) => {
          const [Icon, color, title] = LOOK[s.status]
          return (
            <Collapsible key={s.field} className="data-open:bg-muted rounded-md">
              <Item asChild size="xs" className="flex-nowrap items-start border-0">
                <CollapsibleTrigger onClick={() => s.page != null && s.rect && reveal(s.page, s.rect)}>
                  <ItemMedia variant="icon"><Icon className={color} /></ItemMedia>
                  <ItemContent className="min-w-0 text-left">
                    <ItemTitle>{s.signer}</ItemTitle>
                    <span className="text-muted-foreground">{title}{s.certified ? ", certified" : ""}</span>
                  </ItemContent>
                </CollapsibleTrigger>
              </Item>
              <CollapsibleContent>
              <dl className="grid gap-2 px-3 pb-3 pl-10 text-xs/relaxed [&_dd]:break-words [&_dt]:text-muted-foreground">
                <p>{s.message}</p>
                {s.changes.map((c) => <p key={c} className="text-amber-700 dark:text-amber-400">{c}</p>)}
                {([
                  ["Signed", `${formatDate(s.time)}${s.time_source === "claimed" ? " (signer's clock)" : " (timestamped)"}`],
                  ["Long-Term", s.lasting && "Can be checked without the issuer"], ["Reason", s.reason], ["Location", s.location], ["Issued By", s.issuer], ["Email", s.email], ["Algorithm", s.algorithm],
                ] as const).map(([k, v]) => v && <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}
                {s.chain.length > 0 && <div><dt>Certificate</dt>{s.chain.map((c) => <dd key={c.subject + c.from}>{c.subject}, valid {formatDate(c.from, false)} to {formatDate(c.to, false)}</dd>)}</div>}
                <Button variant="outline" className="mt-1" onClick={async () => {
                  if (await confirm("Clear This Signature?", "The signature is removed from the document. You can undo this.", "Clear Signature", true)) await change("sign.clear", { field: s.field })
                }}>Clear Signature</Button>
              </dl>
              </CollapsibleContent>
            </Collapsible>
          )
        })}
      </div></ScrollArea>
      <PanelFooter><Button variant="outline" className="w-full" onClick={() => set({ dialog: { kind: "sign" } })}>Sign with a Certificate</Button></PanelFooter>
    </>
  )
}
