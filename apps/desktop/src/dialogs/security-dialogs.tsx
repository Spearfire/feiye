import { ScrollArea } from "@/components/ui/scroll-area"
import { BadgeCheck, FilePlus2, Plus } from "lucide-react"
import { useCallback, useEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { Check, Choice, Row, SWATCHES, SwatchGroup, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Field, FieldContent, FieldDescription, FieldLabel, FieldTitle } from "@/components/ui/field"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { attempt, change, PDF, refresh, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { useStore, type Tab } from "@/lib/store"
import type { DocState, Identity, Rect } from "@/lib/types"
import { fileName, formatDate, plural, stem } from "@/lib/utils"
import { addSignature, loadSignatures, trimmed, type SavedSignature } from "@/tools/signatures"
import { close, Modal, Radios } from "./modal"
import { useProtection, type Permissions } from "./protection"

/** True when the document will be saved without protection. */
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }), [tab.id])
  return (
    <Modal title="Password protection" width={480} action="Protect" disabled={!form.ok} onAction={async () => {
      if ((await change("security.set", form.value)) !== undefined) {
        close()
        toast.success("Protection is applied when you save")
      }
    }} extra={now?.protected && <Button type="button" variant="outline" onClick={() => void removeProtection().then((ok) => ok && close())}>Remove protection</Button>}>
      {form.ui}
    </Modal>
  )
}

/** Has an independent authority confirm that the file existed today. */
export function TimestampDialog({ tab }: { tab: Tab }) {
  const [url, setUrl] = useState("")
  useEffect(() => void call<any>("settings.get").then((s) => setUrl(s.timestamp_url ?? ""), () => {}), [])
  return (
    <Modal title="Add a timestamp" width={480} action="Add timestamp" disabled={!/^https?:\/\/./i.test(url.trim())} onAction={async () => {
      const path = await host.pickSave({ title: "Save timestamped document as", name: `${stem(tab.doc.name)} (timestamped).pdf`, filters: PDF })
      if (!path) return
      const state = await attempt(() => call<DocState>("sign.timestamp", { doc: tab.id, path, url: url.trim() }))
      if (!state) return
      void call("settings.set", { timestamp_url: url.trim() }).catch(() => {})
      await refresh(tab.id, state)
      close()
      setPrefs({ left: "signatures" })
      toast.success("Timestamp added")
    }}>
      <Row label="Timestamp server"><TextInput aria-label="Timestamp server" placeholder="Web address" value={url} onChange={(e) => setUrl(e.target.value)} /></Row>
      <FieldDescription>The server confirms the date and that nothing changed since. It receives a checksum, never the document.</FieldDescription>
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
    // What people can see is only removed when asked for.
    setOn(list.map((i) => i.id).filter((id) => !["comments", "form_data", "links", "bookmarks", "signatures", "hidden_text"].includes(id)))
  }), [tab.id])
  return (
    <Modal title="Hidden information" width={480} note={found?.length ? "Choose what to remove. Old versions of the content stored in the file go too." : undefined} action="Remove" disabled={!on.length} danger onAction={async () => {
      const r = await change<{ removed: number }>("sanitize.apply", { items: on })
      if (r) (close(), toast.success(`${plural(r.removed, "item")} removed`))
    }}>
      {!found && <p className="text-muted-foreground text-xs/relaxed">Looking through the document</p>}
      {found?.length === 0 && <p className="text-xs/relaxed">Nothing hidden was found.</p>}
      {found?.map((i) => (
        <div key={i.id} className="grid gap-1">
          <div className="flex justify-between"><Check label={i.label} checked={on.includes(i.id)} onChange={(v) => setOn(v ? [...on, i.id] : on.filter((x) => x !== i.id))} /><span className="text-muted-foreground text-xs tabular-nums">{i.count}</span></div>
          {i.detail && <p className="text-muted-foreground truncate pl-6 text-xs" title={i.detail}>{i.detail}</p>}
        </div>
      ))}
    </Modal>
  )
}

/** Draw, type or import a picture of a signature. */
export function SignPadDialog() {
  const [kind, setKind] = useState<"signature" | "initials">("signature")
  const [how, setHow] = useState<"draw" | "type" | "image">("draw")
  const [text, setText] = useState("")
  const [font, setFont] = useState(0)
  const [ink, setInk] = useState("#1e3a8a")
  const pad = useRef<HTMLCanvasElement>(null)
  const [strokes, setStrokes] = useState<[number, number, number][][]>([])
  const [picture, setPicture] = useState<{ image: string; aspect: number } | null>(null)
  const FONTS = ["'Segoe Script','Bradley Hand',cursive", "'Ink Free','Comic Sans MS',cursive", "'Gabriola','Palatino Linotype',serif"]

  const draw = useCallback(() => {
    const c = pad.current
    if (!c) return
    const g = c.getContext("2d")!
    g.clearRect(0, 0, c.width, c.height)
    g.strokeStyle = g.fillStyle = ink
    g.lineCap = g.lineJoin = "round"
    for (const s of strokes) {
      if (s.length === 1) {
        g.beginPath()
        g.arc(s[0][0], s[0][1], 4, 0, 7)
        g.fill()
      }
      for (let i = 1; i < s.length; i++) {
        const [a, b, d] = [s[Math.max(0, i - 2)], s[i - 1], s[i]]
        // Slower strokes are thicker, like a pen.
        const speed = Math.hypot(d[0] - b[0], d[1] - b[1]) / Math.max(1, d[2] - b[2])
        g.lineWidth = 9 - Math.min(5, speed * 0.8)
        g.beginPath()
        g.moveTo((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
        g.quadraticCurveTo(b[0], b[1], (b[0] + d[0]) / 2, (b[1] + d[1]) / 2)
        g.stroke()
      }
    }
  }, [strokes, ink])
  useEffect(draw, [draw, how])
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
    // White paper becomes transparent so the signature sits on the page, not in a box.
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
    <Modal title="Add a signature" width={544} action="Add" disabled={!ready} onAction={async () => {
      const made = how === "draw" ? trimmed(pad.current!) : how === "type" ? typed() : picture
      if (!made) return
      await addSignature({ kind, ...made })
      close()
    }} extra={how === "draw" && <Button type="button" variant="outline" className="min-w-20" disabled={!strokes.length} onClick={() => setStrokes([])}>Clear</Button>}>
      <Tabs value={how} onValueChange={(v) => setHow(v as typeof how)}>
        <TabsList className="grid w-full grid-cols-3"><TabsTrigger value="draw">Draw</TabsTrigger><TabsTrigger value="type">Type</TabsTrigger><TabsTrigger value="image">Picture</TabsTrigger></TabsList>
        <TabsContent value="draw" className="pt-3">
          <canvas ref={pad} width={1536} height={540} aria-label="Draw your signature here" className="aspect-[1536/540] w-full touch-none rounded-md border bg-white" style={{ cursor: "crosshair" }}
            onPointerDown={(e) => {
              if (e.button) return
              e.currentTarget.setPointerCapture(e.pointerId)
              const p = at(e)
              setStrokes((all) => [...all, [p]])
            }}
            onPointerMove={(e) => {
              if (!(e.buttons & 1)) return
              const p = at(e)
              // Several movements may come before the next frame.
              setStrokes((all) => (all.length ? [...all.slice(0, -1), [...all.at(-1)!, p]] : all))
            }} />
        </TabsContent>
        <TabsContent value="type" className="grid gap-3 pt-3">
          <TextInput autoFocus aria-label="Your name" placeholder={kind === "signature" ? "Your name" : "Your initials"} maxLength={40} value={text} onChange={(e) => setText(e.target.value)} />
          <ToggleGroup type="single" variant="outline" className="grid w-full grid-cols-3" spacing={1} value={String(font)} onValueChange={(v) => v && setFont(+v)}>
            {FONTS.map((f, i) => (
              <ToggleGroupItem key={f} value={String(i)} aria-label={`Style ${i + 1}`} className="h-24 w-full bg-white! text-2xl font-normal data-[state=on]:ring-2 data-[state=on]:ring-ring" style={{ fontFamily: f, color: ink }}><span className="truncate">{text || "Name"}</span></ToggleGroupItem>
            ))}
          </ToggleGroup>
        </TabsContent>
        <TabsContent value="image" className="pt-3">
          <label className="hover:border-primary grid aspect-[1536/540] w-full place-items-center rounded-md border border-dashed bg-white p-4 text-xs/relaxed text-slate-600">
            {picture ? <img src={`data:image/png;base64,${picture.image}`} alt="Your signature" className="max-h-full max-w-full object-contain" /> : "Choose a photo or scan of your signature"}
            <input type="file" accept="image/*" className="sr-only" onChange={(e) => void choose(e.target.files?.[0])} />
          </label>
        </TabsContent>
      </Tabs>
      <div className="flex items-center justify-between">
        <Radios row label="Kind" value={kind} onChange={setKind} options={[["signature", "Signature"], ["initials", "Initials"]]} />
        {how !== "image" && <SwatchGroup label="Ink" value={ink} onChange={setInk} colors={["#1e3a8a", SWATCHES[0], "#dc2626"]} />}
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
  const [tsa, setTsa] = useState("")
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
    void call<any>("settings.get").then((s) => setTsa(s.timestamp_url ?? ""), () => {})
  }, [])
  const one = list?.find((i) => i.id === id)
  const visible = !!rect || !!field
  if (making) return <NewIdentity onDone={(made) => (setMaking(false), void load(made?.id))} />
  const go = async () => {
    const path = await host.pickSave({ title: "Save signed document as", name: `${stem(tab.doc.name)} (signed).pdf`, filters: PDF })
    if (!path) return
    const image = pictures.find((p) => p.id === picture)?.image
    const state = await attempt(() => call<DocState>("sign.apply", {
      doc: tab.id, identity: id, password: password || undefined, path, page, rect, field, reason: reason || undefined, location: location || undefined,
      certify: level === "0" ? undefined : +level, timestamp_url: (!lockdown && tsa.trim()) || undefined, lock, appearance: visible ? { ...look, image_data: image } : undefined,
    }))
    if (!state) return
    void call("settings.set", { timestamp_url: tsa.trim() }).catch(() => {})
    await refresh(tab.id, state)
    close()
    setPrefs({ left: "signatures" })
    toast.success("Document signed")
  }
  return (
    <Modal title={level === "0" ? "Sign with a certificate" : "Certify with a certificate"} width={520} action="Sign" disabled={!one || (one.source === "file" && !password)} onAction={go}
      extra={!!list?.length && <Button type="button" variant="outline" onClick={() => setMaking(true)}><Plus />Add certificate</Button>}>
      {list?.length === 0 && (
        <div className="grid justify-items-center gap-3 py-4 text-center"><BadgeCheck className="text-muted-foreground size-8" /><p className="text-muted-foreground max-w-80 text-xs/relaxed text-pretty">You need a certificate to sign. Use one you were given, or make your own.</p><Button type="button" className="w-words" onClick={() => setMaking(true)}><FilePlus2 />Add certificate</Button></div>
      )}
      {!!list?.length && (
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
          {one?.source === "file" && <Row label="Certificate password"><TextInput type="password" aria-label="Certificate password" value={password} onChange={(e) => setPassword(e.target.value)} /></Row>}
          <Row label="Reason"><TextInput aria-label="Reason" placeholder="Optional" value={reason} onChange={(e) => setReason(e.target.value)} /></Row>
          <Row label="Location"><TextInput aria-label="Location" placeholder="Optional" value={location} onChange={(e) => setLocation(e.target.value)} /></Row>
          <Row label="Afterwards, allow"><Choice label="Allowed changes" value={level} onChange={setLevel} options={[["0", "Any change, which will show"], ["3", "Comments, forms and signing"], ["2", "Forms and signing"], ["1", "Nothing"]]} /></Row>
          <Row label="Timestamp server"><TextInput aria-label="Timestamp server" disabled={lockdown} placeholder={lockdown ? "Off in lockdown" : "Optional web address"} value={lockdown ? "" : tsa} onChange={(e) => setTsa(e.target.value)} /></Row>
          {visible && (
            <>
              <Row label="Picture"><Choice label="Picture" value={picture} onChange={setPicture} options={[["none", "None"], ...pictures.map((p, i) => [p.id, `${p.kind === "signature" ? "Signature" : "Initials"} ${i + 1}`] as const)]} /></Row>
              <div className="grid grid-cols-3 gap-x-4 gap-y-3">
                {([["show_name", "Name"], ["show_date", "Date"], ["show_reason", "Reason"], ["show_location", "Location"], ["show_dn", "Full details"], ["show_labels", "Labels"]] as const).map(([k, l]) => <Check key={k} label={l} checked={look[k]} onChange={(v) => setLook({ ...look, [k]: v })} />)}
              </div>
            </>
          )}
          <Check label="Lock form fields after signing" checked={lock} onChange={setLock} />
        </>
      )}
    </Modal>
  )
}

function NewIdentity({ onDone }: { onDone: (i?: Identity) => void }) {
  const [how, setHow] = useState<"file" | "new">("file")
  const [path, setPath] = useState("")
  const [password, setPassword] = useState("")
  const [name, setName] = useState("")
  const [organization, setOrganization] = useState("")
  const [email, setEmail] = useState("")
  const p12 = [{ name: "Certificate with private key", extensions: ["p12", "pfx"] }]
  const go = async () => {
    let made: Identity | undefined
    if (how === "file") made = await attempt(() => call<Identity>("sign.add_identity", { path, password }))
    else {
      const to = await host.pickSave({ title: "Save certificate as", name: `${name}.p12`, filters: p12 })
      if (!to) return
      made = await attempt(() => call<Identity>("sign.create_identity", { name, organization: organization || undefined, email: email || undefined, path: to, password }))
    }
    if (made) onDone(made)
  }
  return (
    <Modal title="Add a certificate" width={480} action={how === "file" ? "Add" : "Create"} disabled={how === "file" ? !path : !name.trim() || password.length < 8} onAction={go} onCancel={() => onDone()}>
      <Radios label="Certificate source" value={how} onChange={setHow} options={[["file", "Use a certificate file I have (.p12 or .pfx)"], ["new", "Make my own certificate"]]} />
      {how === "file" ? (
        <Row label="File"><Button type="button" variant="outline" className="flex-1 justify-start text-xs/relaxed font-normal" onClick={async () => setPath((await host.pickOpen({ title: "Choose a certificate", filters: p12 }))[0] ?? path)}><span className="truncate">{fileName(path) || "Choose a file"}</span></Button></Row>
      ) : (
        <>
          <Row label="Full name"><TextInput aria-label="Full name" value={name} onChange={(e) => setName(e.target.value)} /></Row>
          <Row label="Organization"><TextInput aria-label="Organization" placeholder="Optional" value={organization} onChange={(e) => setOrganization(e.target.value)} /></Row>
          <Row label="Email"><TextInput aria-label="Email" type="email" placeholder="Optional" value={email} onChange={(e) => setEmail(e.target.value)} /></Row>
        </>
      )}
      <Row label="Password"><TextInput type="password" aria-label="Password" value={password} onChange={(e) => setPassword(e.target.value)} /></Row>
      {how === "new" && <p className="text-muted-foreground text-xs text-pretty">At least 8 characters. Others see your own certificate as unverified until they choose to trust it. For contracts that need a verified identity, get one from a certificate authority.</p>}
    </Modal>
  )
}
