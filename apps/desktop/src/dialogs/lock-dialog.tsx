import { Plus } from "lucide-react"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Choice, Row } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Field, FieldContent, FieldDescription, FieldLabel, FieldTitle } from "@/components/ui/field"
import { ScrollArea } from "@/components/ui/scroll-area"
import { attempt, change } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { useStore, type Tab } from "@/lib/store"
import type { Identity } from "@/lib/types"
import { formatDate } from "@/lib/utils"
import { close, Modal } from "./modal"
import { EVERYTHING, Limits } from "./protection"
import { NewIdentity, removeProtection } from "./security-dialogs"

interface Person extends Identity { mine: boolean }
const CERTIFICATES = [{ name: "Certificates", extensions: ["cer", "crt", "pem", "der"] }]

function about(p: Person) {
  if (p.expired) return "Expired"
  if (p.mine && !p.certificate) return "Add this certificate again to use it here"
  if (!p.receives) return "For signing only"
  return p.mine ? "You, with full control" : `Issued by ${p.issuer}, valid until ${formatDate(p.expires, false)}`
}

export function LockDialog({ tab }: { tab: Tab }) {
  const locked = !!useStore((s) => s.tabs.find((t) => t.id === tab.id)?.doc.security)
  const [people, setPeople] = useState<Person[]>([])
  const [on, setOn] = useState<string[]>([])
  const [perms, setPerms] = useState(EVERYTHING)
  const [making, setMaking] = useState(false)
  const load = async (made?: string) => {
    const mine = (await attempt(() => call<Identity[]>("sign.identities"))) ?? []
    const others = (await attempt(() => call<Identity[]>("sign.people"))) ?? []
    setPeople((now) => {
      const known = [...mine.map((i) => ({ ...i, mine: true })), ...others.map((i) => ({ ...i, mine: false }))]
      const all = [...known.filter((p) => p.receives || p.source === "file"), ...now.filter((p) => !p.mine)]
      return all.filter((p, i) => all.findIndex((q) => q.id === p.id) === i)
    })
    const first = made ?? mine.find((i) => i.receives && !i.expired)?.id
    if (first) setOn((l) => [...new Set([...l, first])])
  }
  useEffect(() => void load(), [])
  const add = async () => {
    const paths = await host.pickOpen({ title: "Add People from Their Certificates", multiple: true, filters: CERTIFICATES })
    const found = paths.length ? await attempt(() => call<Identity[]>("sign.read_people", { paths })) : undefined
    if (!found) return
    setPeople((l) => [...l, ...found.filter((f) => !l.some((p) => p.id === f.id)).map((i) => ({ ...i, mine: false }))])
    setOn((l) => [...new Set([...l, ...found.filter((f) => f.receives && !f.expired).map((f) => f.id)])])
  }
  const chosen = people.filter((p) => on.includes(p.id))
  const owners = chosen.filter((p) => p.mine)
  const others = chosen.filter((p) => !p.mine)
  if (making) return <NewIdentity onDone={(made) => (setMaking(false), void load(made?.id))} />
  return (
    <Modal title="Lock to Certain People" width={520} action="Lock" disabled={!chosen.length}
      note="Only the people you choose can open the document, each with their own certificate. There is no password to share."
      onAction={async () => {
        const certificates = (l: Person[]) => l.map((p) => p.certificate)
        if ((await change("security.lock", { owners: certificates(owners), others: certificates(others), permissions: perms })) === undefined) return
        close()
        toast.success("The lock is applied when you save")
      }}
      extra={locked && <Button type="button" variant="outline" onClick={() => void removeProtection().then((ok) => ok && close())}>Remove Protection</Button>}>
      {people.length > 0 && (
        <ScrollArea className="-mx-1 max-h-60"><div role="group" aria-label="People" className="grid gap-3 p-1">
          {people.map((p) => {
            const off = p.expired || !p.receives
            return (
              <FieldLabel key={p.id}>
                <Field orientation="horizontal" data-disabled={off}>
                  <FieldContent className="gap-1">
                    <FieldTitle>{p.name}</FieldTitle>
                    <FieldDescription>{about(p)}</FieldDescription>
                  </FieldContent>
                  <Checkbox aria-label={p.name} disabled={off} checked={on.includes(p.id)} onCheckedChange={(v) => setOn(v ? [...on, p.id] : on.filter((id) => id !== p.id))} className="mt-0!" />
                </Field>
              </FieldLabel>
            )
          })}
        </div></ScrollArea>
      )}
      <div className="grid w-[round(down,100%,calc(2*var(--dot)))] auto-cols-fr grid-flow-col gap-2">
        <Button type="button" variant="outline" onClick={() => void add()}><Plus />Add People</Button>
        <Button type="button" variant="outline" onClick={() => setMaking(true)}><Plus />Add My Certificate</Button>
      </div>
      {others.length > 0 && <Limits value={perms} onChange={setPerms} />}
      <FieldDescription>
        {chosen.length > 0 && !owners.length
          ? "None of your own certificates is chosen, so you will not be able to open the saved document yourself."
          : "People send you their certificate as a .cer or .crt file. It holds nothing secret. In Feiye they save it with Share My Certificate."}
      </FieldDescription>
    </Modal>
  )
}

export function ShareDialog() {
  const [list, setList] = useState<Identity[] | null>(null)
  const [id, setId] = useState("")
  const load = async (made?: string) => {
    const l = ((await attempt(() => call<Identity[]>("sign.identities"))) ?? []).filter((i) => !i.expired)
    setList(l)
    setId(made ?? (l.find((i) => i.receives) ?? l[0])?.id ?? "")
  }
  useEffect(() => void load(), [])
  if (!list) return null
  if (!list.length) return <NewIdentity onDone={(made) => (made ? void load(made.id) : close())} />
  const one = list.find((i) => i.id === id)
  return (
    <Modal title="Share My Certificate" width={480} action="Save" disabled={!one} onAction={async () => {
      const path = await host.pickSave({ title: "Save Certificate for Others", name: `${one!.name}.cer`, filters: [{ name: "Certificate", extensions: ["cer"] }] })
      if (!path || (await attempt(async () => (await call("sign.share", { identity: id, path }), true))) === undefined) return
      close()
      toast.success("Certificate saved")
    }}>
      <Row label="Certificate"><Choice label="Certificate" value={id} onChange={setId} options={list.map((i) => [i.id, i.name] as const)} /></Row>
      <FieldDescription>Send this file to people who want to lock documents to you or check your signature. It holds your name and public key, and nothing secret.</FieldDescription>
      {one && !one.receives && <FieldDescription>This certificate can only sign. Nobody can lock a document to it.</FieldDescription>}
    </Modal>
  )
}
