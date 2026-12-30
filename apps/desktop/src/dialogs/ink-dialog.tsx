import { ChevronLeft, ChevronRight, FolderOpen } from "lucide-react"
import { useEffect, useMemo, useRef, useState } from "react"
import { Check, Choice, IconButton, NumberInput } from "@/components/parts"
import { FieldDescription } from "@/components/ui/field"
import { Separator } from "@/components/ui/separator"
import { attempt } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { useRatio } from "@/lib/pixels"
import type { Tab } from "@/lib/store"
import { Labelled, Modal } from "./modal"

interface Profile {
  name: string
  path: string
}
interface Plates {
  inks: { name: string; color: [number, number, number] }[]
  width: number
  height: number
  complete: boolean
  data: Uint8Array
}
const OWN = "own"
const ROOM = { width: 400, height: 480 }
const TOO_MUCH = [0, 200, 83]

/** The press that colors are worked out for. The path is null for the one that the document brings along. */
export function usePress(tab: Tab, wanted = true) {
  const [known, setKnown] = useState<{ own: string | null; installed: Profile[] }>()
  const [chosen, setChosen] = useState<string>()
  useEffect(() => void (wanted && attempt(async () => setKnown(await call("inks.profiles", { doc: tab.id })))), [tab.id, wanted])
  const list = known?.installed ?? []
  const value = chosen ?? (known?.own ? OWN : (list[0]?.path ?? OWN))
  const none = known && !known.own && !list.length
  const pick = () => attempt(async () => {
    const [path] = await host.pickOpen({ title: "Choose a Color Profile", filters: [{ name: "Color Profiles", extensions: ["icc", "icm"] }] })
    if (!path) return
    const profile = await call<Profile>("inks.profile", { path })
    setKnown((k) => k && { ...k, installed: [...k.installed.filter((p) => p.path !== path), profile] })
    setChosen(path)
  })
  return {
    ready: !!known,
    exact: !none,
    path: value === OWN ? null : value,
    ui: (
      <div className="flex w-full min-w-0 items-center gap-2">
        <Choice label="Press Profile" className="min-w-0 flex-1" value={value} onChange={setChosen} options={[
          ...(known?.own || none ? [[OWN, known.own ?? "Approximate Colors"] as const] : []),
          ...list.map((p) => [p.path, p.name] as const),
        ]} />
        <IconButton type="button" variant="outline" icon={FolderOpen} label="Choose a Profile File" onClick={() => void pick()} />
      </div>
    ),
  }
}

function unpack(b: ArrayBuffer): Plates {
  const start = 4 + new DataView(b).getUint32(0, true)
  return { ...JSON.parse(new TextDecoder().decode(new Uint8Array(b, 4, start - 4))), data: new Uint8Array(b, start) }
}

/** Lays the inks over each other like a press does. Returns how much of the page has more ink than the limit. */
function print(p: Plates, shown: boolean[], limit: number | null, canvas: HTMLCanvasElement) {
  const { width, height } = canvas
  const picture = new ImageData(width, height)
  const plates = p.inks.flatMap((ink, i) => (shown[i] ? [{
    at: i * p.width * p.height,
    tint: ink.color.map((c) => Float32Array.from({ length: 256 }, (_, a) => 1 - (a / 255) * (1 - c / 255))),
  }] : []))
  let over = 0
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const from = y * p.width + x
      let [r, g, b, total] = [255, 255, 255, 0]
      for (const { at, tint } of plates) {
        const a = p.data[at + from]
        if (!a) continue
        r *= tint[0][a]
        g *= tint[1][a]
        b *= tint[2][a]
        total += a
      }
      if (limit !== null && total / 2.55 > limit + 0.5) {
        over++
        ;[r, g, b] = TOO_MUCH
      }
      picture.data.set([r, g, b, 255], (y * width + x) * 4)
    }
  }
  canvas.getContext("2d")!.putImageData(picture, 0, 0)
  return over / (width * height)
}

export function InkDialog({ tab }: { tab: Tab }) {
  const [page, setPage] = useState(tab.view.page)
  const [plates, setPlates] = useState<Plates>()
  const [busy, setBusy] = useState(true)
  const [hidden, setHidden] = useState<string[]>([])
  const [warn, setWarn] = useState(false)
  const [limit, setLimit] = useState(300)
  const [over, setOver] = useState(0)
  const [point, setPoint] = useState<number | null>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const press = usePress(tab)
  const k = useRatio()
  const count = tab.geometry.length
  const { width, height } = tab.geometry[page]
  const across = Math.floor(Math.min(ROOM.width, (ROOM.height / height) * width) * k)

  useEffect(() => {
    if (!press.ready) return
    let live = true
    setBusy(true)
    setPoint(null)
    void attempt(async () => {
      const b = await host.bytes("inks.render", { doc: tab.id, page, width: across, profile: press.path })
      if (live) setPlates(unpack(b))
    }).finally(() => live && setBusy(false))
    return () => void (live = false)
  }, [tab.id, tab.doc.revision, page, across, press.ready, press.path])

  // An even rest on both sides keeps the page exactly in the middle.
  const size = useMemo(() => {
    const fit = (v: number, room: number) => {
      const dots = Math.min(v, Math.floor(room * k))
      return dots - ((Math.floor(room * k) - dots) % 2)
    }
    return plates && { width: fit(plates.width, ROOM.width), height: fit(plates.height, ROOM.height) }
  }, [plates, k])
  useEffect(() => {
    const c = canvas.current
    if (!c || !plates || !size) return
    Object.assign(c, size)
    setOver(print(plates, plates.inks.map((i) => !hidden.includes(i.name)), warn ? limit : null, c))
  }, [plates, size, hidden, warn, limit])

  const amount = (i: number) => (point === null || !plates ? null : plates.data[i * plates.width * plates.height + point] / 2.55)
  const percent = (v: number | null) => (v === null ? "" : `${Math.round(v)}%`)
  const total = point === null || !plates ? null : plates.inks.reduce((s, ink, i) => s + (hidden.includes(ink.name) ? 0 : amount(i)!), 0)
  return (
    <Modal title="Ink Preview" note="Shows what each ink prints. Point at the page to read the amounts. Comments and form fields are left out." width={680}>
      <div className="grid grid-cols-[minmax(0,1fr)_212px] gap-4">
        <div className="grid min-w-0 content-start gap-2">
          <div className="bg-muted relative overflow-hidden rounded-md" style={{ height: ROOM.height }}>
            <canvas ref={canvas} role="img" aria-label={`Inks on Page ${page + 1}`} data-busy={busy || undefined} className="absolute inset-0 m-auto data-busy:opacity-50"
              style={size && { width: size.width / k, height: size.height / k }}
              onPointerLeave={() => setPoint(null)}
              onPointerMove={(e) => {
                if (!plates || !size) return
                const r = e.currentTarget.getBoundingClientRect()
                const at = (v: number, side: number) => Math.min(side - 1, Math.max(0, Math.floor(v * k)))
                setPoint(at(e.clientY - r.top, size.height) * plates.width + at(e.clientX - r.left, size.width))
              }} />
          </div>
          {count > 1 && (
            <div className="flex items-center justify-between">
              <IconButton type="button" icon={ChevronLeft} label="Previous Page" disabled={page === 0} onClick={() => setPage(page - 1)} />
              <span className="text-xs/relaxed tabular-nums">Page {page + 1} of {count}</span>
              <IconButton type="button" icon={ChevronRight} label="Next Page" disabled={page === count - 1} onClick={() => setPage(page + 1)} />
            </div>
          )}
        </div>
        <div className="grid min-w-0 grid-cols-1 content-start gap-4">
          <div className="grid gap-3" role="group" aria-label="Inks">
            {plates?.inks.map((ink, i) => (
              <div key={ink.name} className="flex items-center gap-2">
                <span className="size-3 shrink-0 rounded-sm border" style={{ background: `rgb(${ink.color})` }} />
                <Check label={ink.name} checked={!hidden.includes(ink.name)} onChange={(on) => setHidden((h) => (on ? h.filter((n) => n !== ink.name) : [...h, ink.name]))} />
                <span className="w-10 shrink-0 text-right text-xs/relaxed tabular-nums">{percent(amount(i))}</span>
              </div>
            ))}
            <div className="flex items-center justify-between text-xs/relaxed font-medium">
              <span>Total Ink</span>
              <span className="tabular-nums">{percent(total)}</span>
            </div>
          </div>
          <Separator />
          <Check label="Mark Too Much Ink" checked={warn} onChange={setWarn} />
          {warn && (
            <>
              <NumberInput label="Ink Limit" unit="%" min={100} max={400} step={10} value={limit} onChange={setLimit} />
              <FieldDescription className="-mt-2 tabular-nums">{over ? `${over < 0.001 ? "Less than 0.1" : +(over * 100).toFixed(1)}% of the page has more ink.` : "No part of the page has more ink."}</FieldDescription>
            </>
          )}
          <Separator />
          <Labelled label="Press Profile">{press.ui}</Labelled>
          {!press.exact && <FieldDescription>No profile for a press is installed, so screen colors are only roughly turned into inks.</FieldDescription>}
          {plates && !plates.complete && <FieldDescription>Some colors on this page could not be taken apart into inks.</FieldDescription>}
        </div>
      </div>
    </Modal>
  )
}
