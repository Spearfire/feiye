import { ScrollArea } from "@/components/ui/scroll-area"
import { BadgeCheck, FilePlus2, Plus } from "lucide-react"
import { useCallback, useEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { ColorPicker, SWATCHES, SwatchGroup } from "@/components/color-picker"
import { Check, Choice, Row, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Field, FieldContent, FieldDescription, FieldLabel, FieldTitle } from "@/components/ui/field"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { attempt, change, PDF, refresh, setPrefs, work } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { showPanel } from "@/lib/sides"
import { defaultPrefs, get, useStore, type Tab } from "@/lib/store"
import type { DocState, Identity, Rect, Signature } from "@/lib/types"
import { fileName, formatDate, plural, stem } from "@/lib/utils"
import { addSignature, centered, curvesOf, loadSignatures, trimmed, type SavedSignature } from "@/tools/signatures"
import { close, Modal, Radios } from "./modal"
import { useProtection, type Permissions } from "./protection"

export async function removeProtection() {
  const ok = (await change("security.remove")) !== undefined
  if (ok) toast.success("Protection is removed when you save")
  return ok
}

interface Security {
  protected: boolean; has_open_password: boolean; has_owner_password: boolean; algorithm: string | null; permissions: Permissions
}
export function ProtectDialog({ tab }: { tab: Tab }) {
  const [now, setNow] = useState<Security | null>(null)
  const form = useProtection()
  useEffect(() => void attempt(async () => {
    const s = await call<Security>("security.get", { doc: tab.id })
    setNow(s)
    if (s.protected) form.load(s.permissions, s.has_owner_password, s.has_open_password)
  }), [tab.id])
  return (
    <Modal title="Password Protection" width={480} action="Protect" disabled={!form.ok} onAction={async () => {
      if ((await change("security.set", form.value)) !== undefined) {
        close()
        toast.success("Protection is applied when you save")
      }
    }} extra={now?.protected && <Button type="button" variant="outline" onClick={() => void removeProtection().then((ok) => ok && close())}>Remove Protection</Button>}>
      {form.ui}
    </Modal>
  )
}

export const TimestampDialog = ({ tab }: { tab: Tab }) => (
  <Stamp tab={tab} title="Add a Timestamp" action="Add Timestamp" ending="timestamped" command="sign.timestamp" done={() => toast.success("Timestamp added")}>
    The server confirms the date and that nothing changed since. It receives a checksum, never the document.
  </Stamp>
)
export const PreserveDialog = ({ tab }: { tab: Tab }) => (
  <Stamp tab={tab} title="Keep Signatures Checkable" action="Save" ending="long-term" command="sign.preserve" done={async () => {
    const list = await attempt(() => call<Signature[]>("sign.list", { doc: tab.id }))
    if (list?.every((s) => s.lasting)) toast.success("The signatures can be checked for years")
    else toast.info("Saved, but this PC does not trust every signer's issuer")
  }}>
    Certificates expire, and issuers stop answering. This asks the issuers of every signature now, keeps their answers in the document and seals them with a timestamp. The issuers learn that a certificate is being checked, and the timestamp server receives a checksum. Neither sees the document. Repeat it every few years.
  </Stamp>
)

function Stamp({ tab, title, action, ending, command, done, children }: { tab: Tab; title: string; action: string; ending: string; command: string; done: () => unknown; children: React.ReactNode }) {
  const [url, setUrl] = useState(get().prefs.timestamp_server || defaultPrefs.timestamp_server)
  return (
    <Modal title={title} width={480} action={action} disabled={!/^https?:\/\/./i.test(url.trim())} onAction={async () => {
      const path = await host.pickSave({ title: "Save As", name: `${stem(tab.doc.name)} (${ending}).pdf`, filters: PDF })
      if (!path) return
      const state = await attempt(() => work<DocState>(command, { doc: tab.id, path, url: url.trim() }))
      if (!state) return
      await refresh(tab.id, state)
      close()
      showPanel("signatures")
      if (get().prefs.timestamp_server) setPrefs({ timestamp_server: url.trim() })
      await done()
    }}>
      <Row label="Timestamp Server"><TextInput aria-label="Timestamp Server" placeholder="Web Address" value={url} onChange={(e) => setUrl(e.target.value)} /></Row>
      <FieldDescription>{children}</FieldDescription>
    </Modal>
  )
}

export function SanitizeDialog({ tab }: { tab: Tab }) {
  const [found, setFound] = useState<{ id: string; label: string; count: number; detail: string }[] | null>(null)
  const [on, setOn] = useState<string[]>([])
  useEffect(() => void attempt(async () => {
    const all = await call<{ id: string; label: string; count: number; detail: string }[]>("sanitize.inspect", { doc: tab.id })
    const list = all.filter((i) => i.count)
    setFound(list)
    setOn(list.map((i) => i.id).filter((id) => !["comments", "form_data", "links", "bookmarks", "signatures", "hidden_text"].includes(id)))
  }), [tab.id])
  return (
    <Modal title="Metadata" width={480} note={found?.length ? "Choose what to remove. Old versions of the content stored in the file go too." : undefined} action="Remove" disabled={!on.length} danger onAction={async () => {
      const r = await change<{ removed: number }>("sanitize.apply", { items: on })
      if (r) (close(), toast.success(`${plural(r.removed, "item")} removed`))
    }}>
      {!found && <p className="text-muted-foreground text-xs/relaxed">Looking through the document</p>}
      {found?.length === 0 && <p className="text-xs/relaxed">No metadata was found.</p>}
      {found?.map((i) => (
        <div key={i.id} className="grid gap-1">
          <div className="flex justify-between"><Check label={i.label} checked={on.includes(i.id)} onChange={(v) => setOn(v ? [...on, i.id] : on.filter((x) => x !== i.id))} /><span className="text-muted-foreground text-xs tabular-nums">{i.count}</span></div>
          {i.detail && <p className="text-muted-foreground truncate pl-6 text-xs" title={i.detail}>{i.detail}</p>}
        </div>
      ))}
    </Modal>
  )
}

/** How long after the last stroke a signature is centered, in milliseconds. */
const PAUSE = 600

export function SignPadDialog() {
  const [kind, setKind] = useState<"signature" | "initials">("signature")
  const [how, setHow] = useState<"draw" | "type" | "image">("draw")
  const [text, setText] = useState("")
  const [font, setFont] = useState(0)
  const [ink, setInk] = useState("#1e3a8a")
  const pad = useRef<HTMLCanvasElement>(null)
  const [lifted, setLifted] = useState(0)
  const [strokes, setStrokes] = useState<[number, number, number][][]>([])
  const [picture, setPicture] = useState<{ image: string; aspect: number } | null>(null)
  const FONTS = ["'Segoe Script','Bradley Hand',cursive", "'Ink Free','Comic Sans MS',cursive", "'Gabriola','Palatino Linotype',serif"]

  const draw = useCallback(() => {
    const c = pad.current
    if (!c) return
    const g = c.getContext("2d")!
    g.clearRect(0, 0, c.width, c.height)
    g.strokeStyle = ink
    g.lineCap = g.lineJoin = "round"
    for (const { from, via, to, width } of curvesOf(strokes)) {
      g.lineWidth = width
      g.beginPath()
      g.moveTo(from[0], from[1])
      g.quadraticCurveTo(via[0], via[1], to[0], to[1])
      g.stroke()
    }
  }, [strokes, ink])
  useEffect(draw, [draw, how])
  const center = useStore((s) => s.prefs.center_signature)
  const drawing = useRef(false)
  useEffect(() => {
    if (!center || !strokes.length || drawing.current) return
    const id = setTimeout(() => {
      const c = pad.current
      if (c && !drawing.current) setStrokes((all) => centered(all, c.width, c.height))
    }, PAUSE)
    return () => clearTimeout(id)
  }, [center, lifted])
  const at = (e: React.PointerEvent): [number, number, number] => {
    const c = pad.current!
    const r = c.getBoundingClientRect()
    return [((e.clientX - r.left) / r.width) * c.width, ((e.clientY - r.top) / r.height) * c.height, e.timeStamp]
  }
  const typed = () => {
    const c = document.createElement("canvas")
    const g = c.getContext("2d")!
    g.font = `200px ${FONTS[font]}`
    c.width = Math.ceil(g.measureText(text).width) + 240
    c.height = 420
    g.font = `200px ${FONTS[font]}`
    g.fillStyle = ink
    g.textBaseline = "middle"
    g.fillText(text, 120, 210)
    return trimmed(c)
  }
  const choose = async (file?: File) => {
    if (!file) return
    const bmp = await createImageBitmap(file).catch(() => null)
    if (!bmp) return void toast.error("This picture could not be read.")
    const c = document.createElement("canvas")
    const k = Math.min(1, 1600 / Math.max(bmp.width, bmp.height))
    c.width = bmp.width * k
    c.height = bmp.height * k
    const g = c.getContext("2d")!
    g.drawImage(bmp, 0, 0, c.width, c.height)
    const d = g.getImageData(0, 0, c.width, c.height)
    for (let i = 0; i < d.data.length; i += 4) {
      const light = Math.min(d.data[i], d.data[i + 1], d.data[i + 2])
      d.data[i + 3] = Math.min(d.data[i + 3], light > 235 ? 0 : light > 170 ? ((235 - light) / 65) * 255 : 255)
    }
    g.putImageData(d, 0, 0)
    setPicture(trimmed(c))
  }
  const ready = how === "draw" ? strokes.length > 0 : how === "type" ? !!text.trim() : !!picture
  return (
    <Modal title="Add a Signature" width={544} action="Add" disabled={!ready} onAction={async () => {
      const made = how === "draw" ? trimmed(pad.current!) : how === "type" ? typed() : picture
      if (!made) return
      await addSignature({ kind, ...made })
      close()
    }} extra={how === "draw" && <Button type="button" variant="outline" className="min-w-20" disabled={!strokes.length} onClick={() => setStrokes([])}>Clear</Button>}>
      <Tabs value={how} onValueChange={(v) => setHow(v as typeof how)}>
        <TabsList className="grid w-full grid-cols-3"><TabsTrigger value="draw">Draw</TabsTrigger><TabsTrigger value="type">Type</TabsTrigger><TabsTrigger value="image">Picture</TabsTrigger></TabsList>
        <TabsContent value="draw" className="grid gap-3 pt-3">
          <canvas ref={pad} width={1536} height={540} aria-label="Draw your signature here" className="aspect-[1536/540] w-full touch-none rounded-md border bg-white" style={{ cursor: "crosshair" }}
            onPointerDown={(e) => {
              if (e.button) return
              e.currentTarget.setPointerCapture(e.pointerId)
              drawing.current = true
              const p = at(e)
              setStrokes((all) => [...all, [p]])
            }}
            onPointerMove={(e) => {
              if (!(e.buttons & 1)) return
              const p = at(e)
              setStrokes((all) => (all.length ? [...all.slice(0, -1), [...all.at(-1)!, p]] : all))
            }}
            onLostPointerCapture={() => {
              drawing.current = false
              setLifted((n) => n + 1)
            }} />
          <Check label="Automatically Center" checked={center} onChange={(center_signature) => setPrefs({ center_signature })} />
        </TabsContent>
        <TabsContent value="type" className="grid gap-3 pt-3">
          <TextInput autoFocus aria-label="Your Name" placeholder={kind === "signature" ? "Your Name" : "Your Initials"} maxLength={40} value={text} onChange={(e) => setText(e.target.value)} />
          <ToggleGroup type="single" variant="outline" className="grid w-full grid-cols-3" spacing={1} value={String(font)} onValueChange={(v) => v && setFont(+v)}>
            {FONTS.map((f, i) => (
              <ToggleGroupItem key={f} value={String(i)} aria-label={`Style ${i + 1}`} className="h-24 w-full bg-white! text-2xl font-normal data-[state=on]:ring-2 data-[state=on]:ring-ring" style={{ fontFamily: f, color: ink }}><span className="truncate">{text || "Name"}</span></ToggleGroupItem>
            ))}
          </ToggleGroup>
        </TabsContent>
        <TabsContent value="image" className="pt-3">
          <label className="hover:border-primary grid aspect-[1536/540] w-full place-items-center rounded-md border border-dashed bg-white p-4 text-xs/relaxed text-slate-600">
            {picture ? <img src={`data:image/png;base64,${picture.image}`} alt="Your Signature" className="max-h-full max-w-full object-contain" /> : "Choose a photo or scan of your signature"}
            <input type="file" accept="image/*" className="sr-only" onChange={(e) => void choose(e.target.files?.[0])} />
          </label>
        </TabsContent>
      </Tabs>
      <div className="flex items-center justify-between">
        <Radios row label="Kind" value={kind} onChange={setKind} options={[["signature", "Signature"], ["initials", "Initials"]]} />
        {how !== "image" && (
          <div className="flex items-center gap-2">
            <SwatchGroup label="Ink" value={ink} onChange={setInk} colors={["#1e3a8a", SWATCHES[0], "#dc2626"]} />
            <ColorPicker label="Ink Color" className="h-6 w-28" value={ink} onChange={setInk} />
          </div>
        )}
      </div>
    </Modal>
  )
}

export function SignDialog({ tab, page, rect, field, certify }: { tab: Tab; page?: number; rect?: Rect; field?: string; certify?: boolean }) {
  const [list, setList] = useState<Identity[] | null>(null)
  const [id, setId] = useState("")
  const [making, setMaking] = useState(false)
  const [password, setPassword] = useState("")
  const [reason, setReason] = useState("")
  const [location, setLocation] = useState("")
  const [level, setLevel] = useState<"0" | "1" | "2" | "3">(certify ? "2" : "0")
  const [tsa, setTsa] = useState(get().prefs.timestamp_server)
  const lockdown = useStore((s) => s.prefs.lockdown)
  const [lock, setLock] = useState(false)
  const [pictures, setPictures] = useState<SavedSignature[]>([])
  const [picture, setPicture] = useState("none")
  const [look, setLook] = useState({ show_name: true, show_date: true, show_reason: true, show_location: true, show_dn: false, show_labels: true })
  const load = async (select?: string) => {
    const l = (await attempt(() => call<Identity[]>("sign.identities"))) ?? []
    setList(l)
    setId(select ?? l.find((i) => !i.expired)?.id ?? "")
  }
  useEffect(() => {
    void load()
    void loadSignatures().then(setPictures)
  }, [])
  const one = list?.find((i) => i.id === id)
  const visible = !!rect || !!field
  if (making) return <NewIdentity onDone={(made) => (setMaking(false), void load(made?.id))} />
  if (!list) return null
  const go = async () => {
    const path = await host.pickSave({ title: "Save Signed Document As", name: `${stem(tab.doc.name)} (signed).pdf`, filters: PDF })
    if (!path) return
    const image = pictures.find((p) => p.id === picture)?.image
    const state = await attempt(() => work<DocState>("sign.apply", {
      doc: tab.id, identity: id, password: password || undefined, path, page, rect, field, reason: reason || undefined, location: location || undefined,
      certify: level === "0" ? undefined : +level, timestamp_url: (!lockdown && tsa.trim()) || undefined, lock, appearance: visible ? { ...look, image_data: image } : undefined,
    }))
    if (!state) return
    await refresh(tab.id, state)
    close()
    showPanel("signatures")
    setPrefs({ timestamp_server: tsa.trim() })
    toast.success("Document signed")
  }
  return (
    <Modal title={level === "0" ? "Sign with a Certificate" : "Certify with a Certificate"} width={520} action="Sign" disabled={!one || (one.source === "file" && !password)} onAction={go}
      extra={!!list.length && <Button type="button" variant="outline" onClick={() => setMaking(true)}><Plus />Add Certificate</Button>}>
      {!list.length && (
        <div className="grid justify-items-center gap-3 py-4 text-center"><BadgeCheck className="text-muted-foreground size-8" /><p className="text-muted-foreground max-w-80 text-xs/relaxed text-pretty">You need a certificate to sign. Use one you were given, or make your own.</p><Button type="button" className="w-words" onClick={() => setMaking(true)}><FilePlus2 />Add Certificate</Button></div>
      )}
      {!!list.length && (
        <>
          <ScrollArea className="-mx-1 max-h-44"><RadioGroup aria-label="Certificate" value={id} onValueChange={setId} className="p-1">
            {list.map((i) => (
              <FieldLabel key={i.id}>
                <Field orientation="horizontal" data-disabled={i.expired}>
                  <FieldContent className="gap-1">
                    <FieldTitle>{i.name}</FieldTitle>
                    <FieldDescription>{i.expired ? "Expired" : `Issued by ${i.issuer}, valid until ${formatDate(i.expires, false)}`}</FieldDescription>
                  </FieldContent>
                  <RadioGroupItem value={i.id} aria-label={i.name} disabled={i.expired} className="mt-0!" />
                </Field>
              </FieldLabel>
            ))}
          </RadioGroup></ScrollArea>
          {one?.source === "file" && <Row label="Certificate Password"><TextInput type="password" aria-label="Certificate Password" value={password} onChange={(e) => setPassword(e.target.value)} /></Row>}
          <Row label="Reason"><TextInput aria-label="Reason" placeholder="Optional" value={reason} onChange={(e) => setReason(e.target.value)} /></Row>
          <Row label="Location"><TextInput aria-label="Location" placeholder="Optional" value={location} onChange={(e) => setLocation(e.target.value)} /></Row>
          <Row label="Afterwards, Allow"><Choice label="Allowed Changes" value={level} onChange={setLevel} options={[["0", "Any Change, Which Will Show"], ["3", "Comments, Forms and Signing"], ["2", "Forms and Signing"], ["1", "Nothing"]]} /></Row>
          <Row label="Timestamp Server"><TextInput aria-label="Timestamp Server" disabled={lockdown} placeholder={lockdown ? "Off in Lockdown" : "None"} value={lockdown ? "" : tsa} onChange={(e) => setTsa(e.target.value)} /></Row>
          {visible && (
            <>
              <Row label="Picture"><Choice label="Picture" value={picture} onChange={setPicture} options={[["none", "None"], ...pictures.map((p, i) => [p.id, `${p.kind === "signature" ? "Signature" : "Initials"} ${i + 1}`] as const)]} /></Row>
              <div className="grid grid-cols-3 gap-x-4 gap-y-3">
                {([["show_name", "Name"], ["show_date", "Date"], ["show_reason", "Reason"], ["show_location", "Location"], ["show_dn", "Full Details"], ["show_labels", "Labels"]] as const).map(([k, l]) => <Check key={k} label={l} checked={look[k]} onChange={(v) => setLook({ ...look, [k]: v })} />)}
              </div>
            </>
          )}
          <Check label="Lock Form Fields After Signing" checked={lock} onChange={setLock} />
        </>
      )}
    </Modal>
  )
}

export function NewIdentity({ onDone }: { onDone: (i?: Identity) => void }) {
  const [how, setHow] = useState<"file" | "new">("file")
  const [path, setPath] = useState("")
  const [password, setPassword] = useState("")
  const [name, setName] = useState("")
  const [organization, setOrganization] = useState("")
  const [email, setEmail] = useState("")
  const p12 = [{ name: "Certificate with Private Key", extensions: ["p12", "pfx"] }]
  const go = async () => {
    let made: Identity | undefined
    if (how === "file") made = await attempt(() => call<Identity>("sign.add_identity", { path, password }))
    else {
      const to = await host.pickSave({ title: "Save Certificate As", name: `${name}.p12`, filters: p12 })
      if (!to) return
      made = await attempt(() => call<Identity>("sign.create_identity", { name, organization: organization || undefined, email: email || undefined, path: to, password }))
    }
    if (made) onDone(made)
  }
  return (
    <Modal title="Add a Certificate" width={480} action={how === "file" ? "Add" : "Create"} disabled={how === "file" ? !path : !name.trim() || password.length < 8} onAction={go} onCancel={() => onDone()}>
      <Radios label="Certificate Source" value={how} onChange={setHow} options={[["file", "Use a Certificate File I Have (.p12 or .pfx)"], ["new", "Make My Own Certificate"]]} />
      {how === "file" ? (
        <Row label="File"><Button type="button" variant="outline" className="flex-1 justify-start text-xs/relaxed font-normal" onClick={async () => setPath((await host.pickOpen({ title: "Choose a Certificate", filters: p12 }))[0] ?? path)}><span className="truncate">{fileName(path) || "Choose a File"}</span></Button></Row>
      ) : (
        <>
          <Row label="Full Name"><TextInput aria-label="Full Name" value={name} onChange={(e) => setName(e.target.value)} /></Row>
          <Row label="Organization"><TextInput aria-label="Organization" placeholder="Optional" value={organization} onChange={(e) => setOrganization(e.target.value)} /></Row>
          <Row label="Email"><TextInput aria-label="Email" type="email" placeholder="Optional" value={email} onChange={(e) => setEmail(e.target.value)} /></Row>
        </>
      )}
      <Row label="Password"><TextInput type="password" aria-label="Password" value={password} onChange={(e) => setPassword(e.target.value)} /></Row>
      {how === "new" && <p className="text-muted-foreground text-xs text-pretty">At least 8 characters. Others see your own certificate as unverified until they choose to trust it. For contracts that need a verified identity, get one from a certificate authority.</p>}
    </Modal>
  )
}
