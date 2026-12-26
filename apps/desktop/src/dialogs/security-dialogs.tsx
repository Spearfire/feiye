import { BadgeCheck, FilePlus2, Plus } from "lucide-react"
import { useCallback, useEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { Check, Choice, Row, SWATCHES, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { attempt, change, PDF, refresh, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import type { Tab } from "@/lib/store"
import type { DocState, Identity, Rect } from "@/lib/types"
import { cn, formatDate, plural } from "@/lib/utils"
import { addSignature, loadSignatures, trimmed, type SavedSignature } from "@/tools/signatures"
import { close, Modal, Radios } from "./modal"

interface Security {
  protected: boolean; has_open_password: boolean; has_owner_password: boolean; algorithm: string | null
  permissions: { print: "none" | "low" | "high"; change: "none" | "assemble" | "fill" | "comment" | "any"; copy: boolean; accessibility: boolean }
}
export function ProtectDialog({ tab }: { tab: Tab }) {
  const [now, setNow] = useState<Security | null>(null)
  const [open, setOpen] = useState("")
  const [again, setAgain] = useState("")
  const [limit, setLimit] = useState(false)
  const [owner, setOwner] = useState("")
  const [perms, setPerms] = useState<Security["permissions"]>({ print: "high", change: "any", copy: true, accessibility: true })
  const [algorithm, setAlgorithm] = useState<"aes256" | "aes128">("aes256")
  useEffect(() => void attempt(async () => {
    const s = await call<Security>("security.get", { doc: tab.id })
    setNow(s)
    if (s.protected) (setPerms(s.permissions), setLimit(s.has_owner_password))
  }), [tab.id])
  const mismatch = !!open && !!again && open !== again
  const ok = (!!open && open === again) || (!open && limit)
  const strong = open.length >= 12
  return (
    <Modal title="Password protection" width={480} action="Protect" disabled={!ok || (limit && !owner)} onAction={async () => {
      if (limit && open && owner === open) return void toast.error("Use a different password for permissions than for opening.")
      if ((await change("security.set", { open_password: open || undefined, owner_password: limit ? owner : undefined, permissions: limit ? perms : { print: "high", change: "any", copy: true, accessibility: true }, algorithm }).then(() => true))) {
        close()
        toast.success("Protection is applied when you save")
      }
    }} extra={now?.protected && <Button type="button" size="sm" variant="outline" onClick={() => void change("security.remove").then(() => (close(), toast.success("Protection is removed when you save")))}>Remove protection</Button>}>
      <Row label="Password to open"><TextInput type="password" aria-label="Password to open" autoComplete="new-password" value={open} onChange={(e) => setOpen(e.target.value)} /></Row>
      {open && <Row label="Repeat it"><TextInput type="password" aria-label="Repeat password" autoComplete="new-password" aria-invalid={mismatch} value={again} onChange={(e) => setAgain(e.target.value)} /></Row>}
      {open && <p className={cn("text-xs", mismatch ? "text-destructive" : "text-muted-foreground")}>{mismatch ? "The passwords are different." : strong ? "There is no way to recover a forgotten password." : "Longer is safer: use at least 12 characters. There is no way to recover it."}</p>}
      <Check label="Limit what others can do" checked={limit} onChange={setLimit} />
      {limit && (
        <>
          <Row label="Permissions password"><TextInput type="password" aria-label="Permissions password" autoComplete="new-password" value={owner} onChange={(e) => setOwner(e.target.value)} /></Row>
          <Row label="Printing"><Choice label="Printing" value={perms.print} onChange={(print) => setPerms({ ...perms, print })} options={[["high", "Allowed"], ["low", "Low resolution only"], ["none", "Not allowed"]]} /></Row>
          <Row label="Changes"><Choice label="Changes" value={perms.change} onChange={(c) => setPerms({ ...perms, change: c })} options={[["any", "Anything except extracting"], ["comment", "Comments and form filling"], ["fill", "Form filling and signing"], ["assemble", "Page organizing"], ["none", "None"]]} /></Row>
          <Check label="Allow copying text and images" checked={perms.copy} onChange={(copy) => setPerms({ ...perms, copy })} />
          <Check label="Allow screen readers" checked={perms.accessibility} onChange={(accessibility) => setPerms({ ...perms, accessibility })} />
          <p className="text-muted-foreground text-xs text-pretty">Limits rely on the other app respecting them. Only a password to open truly locks the content.</p>
        </>
      )}
      <Row label="Encryption"><Choice label="Encryption" value={algorithm} onChange={setAlgorithm} options={[["aes256", "AES-256, recommended"], ["aes128", "AES-128, for older apps"]]} /></Row>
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
    setOn(list.map((i) => i.id))
  }), [tab.id])
  return (
    <Modal title="Hidden information" width={480} note={found?.length ? "Choose what to remove. Old versions of the content stored in the file go too." : undefined} action="Remove" disabled={!on.length} danger onAction={async () => {
      const r = await change<{ removed: number }>("sanitize.apply", { items: on })
      if (r) (close(), toast.success(`${plural(r.removed, "item")} removed`))
    }}>
      {!found && <p className="text-muted-foreground text-[13px]">Looking through the document</p>}
      {found?.length === 0 && <p className="text-[13px]">Nothing hidden was found.</p>}
      {found?.map((i) => (
        <div key={i.id} className="grid gap-0.5">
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
    c.width = 2400
    c.height = 420
    const g = c.getContext("2d")!
    g.font = `200px ${FONTS[font]}`
    g.fillStyle = ink
    g.textBaseline = "middle"
    g.fillText(text, 60, 210)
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
    <Modal title="Add a signature" width={560} action="Add" disabled={!ready} onAction={async () => {
      const made = how === "draw" ? trimmed(pad.current!) : how === "type" ? typed() : picture
      if (!made) return
      await addSignature({ kind, ...made })
      close()
    }} extra={how === "draw" && <Button type="button" size="sm" variant="outline" className="min-w-20" disabled={!strokes.length} onClick={() => setStrokes([])}>Clear</Button>}>
      <Tabs value={how} onValueChange={(v) => setHow(v as typeof how)}>
        <TabsList className="grid w-full grid-cols-3"><TabsTrigger value="draw">Draw</TabsTrigger><TabsTrigger value="type">Type</TabsTrigger><TabsTrigger value="image">Picture</TabsTrigger></TabsList>
        <TabsContent value="draw" className="pt-3">
          <canvas ref={pad} width={1536} height={540} aria-label="Draw your signature here" className="aspect-[1536/540] w-full touch-none rounded-md border bg-white" style={{ cursor: "crosshair" }}
            onPointerDown={(e) => (e.currentTarget.setPointerCapture(e.pointerId), setStrokes([...strokes, [at(e)]]))}
            onPointerMove={(e) => e.buttons && strokes.length && setStrokes([...strokes.slice(0, -1), [...strokes.at(-1)!, at(e)]])} />
        </TabsContent>
        <TabsContent value="type" className="grid gap-3 pt-3">
          <TextInput autoFocus aria-label="Your name" placeholder={kind === "signature" ? "Your name" : "Your initials"} maxLength={40} value={text} onChange={(e) => setText(e.target.value)} />
          <div className="grid grid-cols-3 gap-2">
            {FONTS.map((f, i) => (
              <button key={f} type="button" aria-label={`Style ${i + 1}`} aria-pressed={font === i} onClick={() => setFont(i)} className="aria-pressed:border-primary aria-pressed:ring-primary h-24 truncate rounded-md border bg-white px-2 text-2xl outline-none focus-visible:ring-2 aria-pressed:ring-1" style={{ fontFamily: f, color: ink }}>{text || "Name"}</button>
            ))}
          </div>
        </TabsContent>
        <TabsContent value="image" className="pt-3">
          <label className="hover:border-primary grid aspect-[1536/540] w-full place-items-center rounded-md border border-dashed bg-white p-4 text-[13px] text-slate-600">
            {picture ? <img src={`data:image/png;base64,${picture.image}`} alt="Your signature" className="max-h-full max-w-full object-contain" /> : "Choose a photo or scan of your signature"}
            <input type="file" accept="image/*" className="sr-only" onChange={(e) => void choose(e.target.files?.[0])} />
          </label>
        </TabsContent>
      </Tabs>
      <div className="flex items-center justify-between">
        <Radios row label="Kind" value={kind} onChange={setKind} options={[["signature", "Signature"], ["initials", "Initials"]]} />
        {how !== "image" && <div className="flex gap-1.5">{["#1e3a8a", SWATCHES[0], "#dc2626"].map((c) => <button key={c} type="button" aria-label={`Ink ${c}`} aria-pressed={ink === c} onClick={() => setInk(c)} className="aria-pressed:ring-ring ring-offset-background size-6 rounded-full border ring-offset-2 outline-none focus-visible:ring-2 aria-pressed:ring-2" style={{ background: c }} />)}</div>}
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
    const path = await host.pickSave({ title: "Save signed document as", name: `${tab.doc.name.replace(/\.pdf$/i, "")} (signed).pdf`, filters: PDF })
    if (!path) return
    const image = pictures.find((p) => p.id === picture)?.image
    const state = await attempt(() => call<DocState>("sign.apply", {
      doc: tab.id, identity: id, password: password || undefined, path, page, rect, field, reason: reason || undefined, location: location || undefined,
      certify: level === "0" ? undefined : +level, timestamp_url: tsa.trim() || undefined, lock, appearance: visible ? { ...look, image_data: image } : undefined,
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
      extra={<Button type="button" size="sm" variant="outline" onClick={() => setMaking(true)}><Plus />Add certificate</Button>}>
      {list?.length === 0 && (
        <div className="grid justify-items-center gap-3 py-4 text-center"><BadgeCheck className="text-muted-foreground size-8" /><p className="text-muted-foreground max-w-80 text-[13px] text-pretty">You need a certificate to sign. Use one you were given, or make your own.</p><Button type="button" size="sm" onClick={() => setMaking(true)}><FilePlus2 />Add certificate</Button></div>
      )}
      {!!list?.length && (
        <>
          <div role="radiogroup" aria-label="Certificate" className="grid max-h-44 gap-1.5 overflow-y-auto p-0.5">
            {list.map((i) => (
              <button key={i.id} type="button" role="radio" aria-checked={id === i.id} disabled={i.expired} onClick={() => setId(i.id)}
                className="aria-checked:border-primary aria-checked:ring-primary hover:bg-accent grid gap-0.5 rounded-md border px-3 py-2 text-left outline-none focus-visible:ring-2 disabled:opacity-50 aria-checked:ring-1">
                <span className="truncate text-[13px] font-medium">{i.name}</span>
                <span className="text-muted-foreground truncate text-xs">{i.expired ? "Expired" : `Issued by ${i.issuer}, valid until ${formatDate(i.expires)}`}</span>
              </button>
            ))}
          </div>
          {one?.source === "file" && <Row label="Certificate password"><TextInput type="password" aria-label="Certificate password" value={password} onChange={(e) => setPassword(e.target.value)} /></Row>}
          <Row label="Reason"><TextInput aria-label="Reason" placeholder="Optional" value={reason} onChange={(e) => setReason(e.target.value)} /></Row>
          <Row label="Location"><TextInput aria-label="Location" placeholder="Optional" value={location} onChange={(e) => setLocation(e.target.value)} /></Row>
          <Row label="Afterwards, allow"><Choice label="Allowed changes" value={level} onChange={setLevel} options={[["0", "Any change, which will show"], ["3", "Comments, forms and signing"], ["2", "Forms and signing"], ["1", "Nothing"]]} /></Row>
          <Row label="Timestamp server"><TextInput aria-label="Timestamp server" placeholder="Optional web address" value={tsa} onChange={(e) => setTsa(e.target.value)} /></Row>
          {visible && (
            <>
              <Row label="Picture"><Choice label="Picture" value={picture} onChange={setPicture} options={[["none", "None"], ...pictures.map((p, i) => [p.id, `${p.kind === "signature" ? "Signature" : "Initials"} ${i + 1}`] as const)]} /></Row>
              <div className="grid grid-cols-3 gap-2.5">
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
        <Row label="File"><Button type="button" variant="outline" size="sm" className="flex-1 justify-start text-[13px] font-normal" onClick={async () => setPath((await host.pickOpen({ title: "Choose a certificate", filters: p12 }))[0] ?? path)}><span className="truncate">{path.split(/[\\/]/).pop() || "Choose a file"}</span></Button></Row>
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
