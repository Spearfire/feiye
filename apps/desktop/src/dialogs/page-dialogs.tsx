/** Crop, resize and replace pages, type a zoom, set the scale of measurements. */
import { useState } from "react"
import { Check, Choice, NumberInput, Row } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { pickTool } from "@/lib/actions"
import { change, PDF, setPrefs, withPassword } from "@/lib/docs"
import { host } from "@/lib/host"
import { get, useStore, type Tab } from "@/lib/store"
import { UNITS } from "@/panels/markup-tools"
import { viewer, zoomTo } from "@/viewer/api"
import { close, closeIf, Labelled, Modal, usePageRange } from "./modal"

/** Points in one of the chosen unit. */
const PT = { mm: 72 / 25.4, in: 72, pt: 1 }

export function CropDialog({ tab }: { tab: Tab }) {
  const units = useStore((s) => s.prefs.units)
  const [m, setM] = useState([0, 0, 0, 0])
  const range = usePageRange(tab, "current")
  const size = tab.geometry[range.pages?.[0] ?? tab.view.page]
  const pt = m.map((v) => v * PT[units])
  const fits = pt[0] + pt[2] < size.height - 1 && pt[1] + pt[3] < size.width - 1
  return (
    <Modal title="Crop pages" action="Crop" disabled={!range.ok || !fits || m.every((v) => !v)}
      onAction={async () => closeIf(await change("page.crop", { pages: range.pages, margins: pt }))}
      extra={<Button type="button" variant="outline" disabled={!range.ok} onClick={() => void change("page.crop", { pages: range.pages }).then(closeIf)}>Show whole page</Button>}>
      {["Top", "Right", "Bottom", "Left"].map((side, i) => (
        <Row key={side} label={side}><NumberInput label={side} unit={units} min={0} step={units === "in" ? 0.1 : 1} value={m[i]} onChange={(v) => setM(m.map((o, k) => (k === i ? v : o)))} /></Row>
      ))}
      {range.ui && <Labelled label="Pages">{range.ui}</Labelled>}
      <Button type="button" variant="outline" onClick={() => (close(), pickTool("crop"))}>Draw the area on the page instead</Button>
      <FieldDescription>{fits ? "Cropping hides what is outside. It does not delete it." : "That would leave nothing of the page."}</FieldDescription>
    </Modal>
  )
}

const PAPER = { a4: ["A4", 595.28, 841.89], letter: ["Letter", 612, 792], legal: ["Legal", 612, 1008], a3: ["A3", 841.89, 1190.55], a5: ["A5", 419.53, 595.28], custom: ["Custom", 0, 0] } as const
export function ResizeDialog({ tab }: { tab: Tab }) {
  const units = useStore((s) => s.prefs.units)
  const range = usePageRange(tab)
  const now = tab.geometry[tab.view.page]
  const round = (pt: number) => Math.round((pt / PT[units]) * 100) / 100
  const [paper, setPaper] = useState<keyof typeof PAPER>("a4")
  const [w, setW] = useState(round(now.width))
  const [h, setH] = useState(round(now.height))
  const [turn, setTurn] = useState(now.width > now.height)
  const [scale, setScale] = useState(true)
  const [, pw, ph] = PAPER[paper]
  const [width, height] = paper === "custom" ? [w * PT[units], h * PT[units]] : turn ? [ph, pw] : [pw, ph]
  return (
    <Modal title="Change page size" action="Apply" disabled={!range.ok} onAction={async () => closeIf(await change("page.resize", { pages: range.pages, width, height, scale_content: scale }))}>
      <Row label="Size"><Choice label="Size" value={paper} onChange={setPaper} options={(Object.keys(PAPER) as (keyof typeof PAPER)[]).map((k) => [k, PAPER[k][0]] as const)} /></Row>
      {paper === "custom" ? (
        <>
          <Row label="Width"><NumberInput label="Width" unit={units} min={1} max={14400 / PT[units]} value={w} onChange={setW} /></Row>
          <Row label="Height"><NumberInput label="Height" unit={units} min={1} max={14400 / PT[units]} value={h} onChange={setH} /></Row>
        </>
      ) : <Row label="Orientation"><Choice label="Orientation" value={turn ? "wide" : "tall"} onChange={(v) => setTurn(v === "wide")} options={[["tall", "Portrait"], ["wide", "Landscape"]]} /></Row>}
      <Check label="Scale the content to match" checked={scale} onChange={setScale} />
      {range.ui && <Labelled label="Pages">{range.ui}</Labelled>}
    </Modal>
  )
}

export function ReplaceDialog({ tab }: { tab: Tab }) {
  const range = usePageRange(tab, "current")
  const [from, setFrom] = useState(1)
  return (
    <Modal title="Replace pages" note="Swaps the pages for those of another PDF. Comments and links stay." action="Choose file" disabled={!range.ok} onAction={async () => {
      const [path] = await host.pickOpen({ title: "Replace with pages from", filters: PDF })
      if (!path) return
      const pages = range.pages ?? Array.from({ length: tab.doc.page_count }, (_, i) => i)
      const { call } = await import("@/lib/host")
      const password = await withPassword(path, async (password) => (await call("doc.probe", { path, password }), password ?? "")).catch((e) => (void import("sonner").then((s) => s.toast.error(e.message)), null))
      if (password == null) return
      await change("page.replace", { pages, path, password: password || undefined, from: from - 1 })
      close()
    }}>
      {range.ui && <Labelled label="Replace">{range.ui}</Labelled>}
      <Row label="Start with its page"><NumberInput label="Start with its page" min={1} value={from} onChange={(v) => setFrom(Math.round(v))} /></Row>
    </Modal>
  )
}

export function ZoomDialog() {
  const [v, setV] = useState(Math.round((viewer()?.zoom() ?? 1) * 100))
  return (
    <Modal title="Zoom to" width={320} action="Zoom" onAction={() => (close(), zoomTo(v / 100))}>
      <Row label="Size"><NumberInput label="Zoom" unit="%" min={5} max={6400} step={10} value={v} onChange={setV} /></Row>
    </Modal>
  )
}

/** A line drawn along something of known length sets the scale of all measurements. */
export function CalibrateDialog({ tab, length }: { tab: Tab; length: number }) {
  const m = get().prefs.measure
  const [unit, setUnit] = useState(UNITS.find((u) => u[0] === m.unit)?.[0] ?? UNITS[0][0])
  const [real, setReal] = useState(+(length * m.scale).toFixed(m.precision))
  const old = tab.annots?.filter((a) => a.measure && !a.locked).map((a) => a.id) ?? []
  const [again, setAgain] = useState(true)
  const scale = real / length
  return (
    <Modal title="Set the scale" note="How long is the line you drew in reality?" action="Set scale" disabled={!(real > 0)} onAction={async () => {
      const measure = { ...m, unit, scale }
      setPrefs({ measure })
      if (again && old.length && (await change("annot.update", { ids: old, patch: { measure } })) === undefined) return
      close()
    }}>
      <Row label="Real length"><NumberInput label="Real length" min={0} value={real} onChange={setReal} /></Row>
      <Row label="Unit"><Choice label="Unit" value={unit} onChange={setUnit} options={UNITS.map(([u, l]) => [u, l] as const)} /></Row>
      {old.length > 0 && <Check label={old.length > 1 ? `Update the ${old.length} measurements already made` : "Update the measurement already made"} checked={again} onChange={setAgain} />}
      <FieldDescription className="tabular-nums">Scale 1 to {(scale / UNITS.find((u) => u[0] === unit)![2]).toLocaleString(undefined, { maximumSignificantDigits: 5 })}</FieldDescription>
    </Modal>
  )
}
