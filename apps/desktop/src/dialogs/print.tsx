import { ScrollArea } from "@/components/ui/scroll-area"
import { ChevronLeft, ChevronRight, Settings2 } from "lucide-react"
import { useEffect, useMemo, useRef, useState } from "react"
import { toast } from "sonner"
import { Check, Choice, IconButton, NumberInput, Row, Section } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { Spinner } from "@/components/ui/spinner"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { attempt, PDF, runJob } from "@/lib/docs"
import { call, host } from "@/lib/host"
import type { Tab } from "@/lib/store"
import type { PrinterCaps, PrintLayout, Printer } from "@/lib/types"
import { plural } from "@/lib/utils"
import { close, Modal, usePageRange } from "./modal"

type LayoutType = "size" | "poster" | "multiple" | "booklet"
/** What the dialog remembers between prints. */
const initial = {
  printer: "",
  copies: 1,
  collate: true,
  color: "color" as "color" | "gray" | "mono",
  save_ink: "off" as "off" | "low" | "medium" | "high",
  keep_text_dark: true,
  subset: "all" as "all" | "odd" | "even",
  reverse: false,
  type: "size" as LayoutType,
  mode: "shrink" as "fit" | "fill" | "actual" | "shrink" | "custom",
  scale: 100,
  /** Paper as large as each page: the default for files, so nothing is added around the page. */
  own_size: null as boolean | null,
  poster_scale: 200,
  overlap: 14,
  cut_marks: true,
  labels: false,
  only_large: false,
  cols: 2,
  rows: 1,
  /** Chosen as a number of pages, so rows and columns may swap to keep pages upright. */
  either_way: true,
  order: "horizontal" as "horizontal" | "horizontal_reversed" | "vertical" | "vertical_reversed",
  border: false,
  gap: 0,
  booklet: "both" as "both" | "front" | "back",
  binding: "left" as "left" | "right" | "left_tall" | "right_tall",
  paper: null as string | number | null,
  orientation: "auto" as "auto" | "portrait" | "landscape",
  auto_rotate: true,
  center: true,
  duplex: "off" as "off" | "long" | "short",
  bin: null as string | number | null,
  content: "markups" as "document" | "markups" | "stamps" | "forms_only",

  dpi: 300,
}
type Options = typeof initial

const layoutOf = (o: Options) => {
  switch (o.type) {
    case "size": return { type: "size", mode: o.mode, scale: o.scale, paper_from_pdf: o.own_size ?? o.printer === "pdf" }
    case "poster": return { type: "poster", scale: o.poster_scale, overlap: o.overlap, cut_marks: o.cut_marks, labels: o.labels, only_large: o.only_large }
    case "multiple": return { type: "multiple", cols: o.cols, rows: o.rows, either_way: o.either_way, order: o.order, border: o.border, gap: o.gap }
    case "booklet": return { type: "booklet", subset: o.booklet, binding: o.binding }
  }
}

export function PrintDialog({ tab }: { tab: Tab }) {
  const [printers, setPrinters] = useState<Printer[]>([])
  const [caps, setCaps] = useState<PrinterCaps | null>(null)
  const [o, setAll] = useState<Options>(initial)
  const [loaded, setLoaded] = useState(false)
  const [layout, setLayout] = useState<PrintLayout | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [side, setSide] = useState(0)
  const range = usePageRange(tab)
  const patch = (p: Partial<Options>) => setAll((s) => ({ ...s, ...p }))

  useEffect(() => {
    void attempt(async () => {
      const [list, saved] = await Promise.all([call<Printer[]>("print.printers"), call<any>("settings.get")])
      const last: Partial<Options> = saved.print ?? {}
      const printer = list.find((p) => p.id === last.printer) ?? list.find((p) => p.default) ?? list[0]
      setPrinters(list)
      // What only made sense for the last document is not carried over.
      const { subset, reverse, type, booklet, orientation, own_size, copies, ...lasting } = last
      setAll({ ...initial, ...lasting, printer: printer?.id ?? "pdf" })
      setLoaded(true)
    })
  }, [])
  useEffect(() => {
    if (!o.printer) return
    let live = true
    void attempt(() => call<PrinterCaps>("print.capabilities", { printer: o.printer })).then((c) => {
      if (!live || !c) return
      setCaps(c)
      setAll((s) => ({
        ...s,
        paper: c.papers.some((p) => p.id === s.paper) ? s.paper : c.default_paper,
        bin: c.bins.some((b) => b.id === s.bin) ? s.bin : null,
        duplex: c.duplex ? s.duplex : "off",
        color: c.color || s.color !== "color" ? s.color : "gray",
        copies: Math.min(s.copies, Math.max(1, c.max_copies)),
      }))
    })
    return () => void (live = false)
  }, [o.printer])

  const pdf = o.printer === "pdf"
  const own = o.type === "size" && (o.own_size ?? pdf)
  const settings = useMemo(() => ({
    printer: o.printer, copies: o.copies, collate: o.collate, color: o.color, save_ink: o.save_ink, keep_text_dark: o.keep_text_dark, pages: range.pages ?? undefined,
    subset: o.subset, reverse: o.reverse, layout: layoutOf(o), paper: o.paper ?? undefined, orientation: own ? "auto" : o.orientation, auto_rotate: o.auto_rotate, center: o.center,
    duplex: o.type === "booklet" && o.booklet === "both" && caps?.duplex ? "short" : o.duplex, bin: o.bin ?? undefined, content: o.content, as_image: o.printer !== "pdf", dpi: o.dpi, job_name: tab.doc.name,
  }), [o, caps, tab.doc.name, JSON.stringify(range.pages)])

  useEffect(() => {
    if (!loaded || !caps || !range.ok) return
    let live = true
    // Typing in a number box should not queue one layout per keystroke.
    const timer = setTimeout(() => {
      call<PrintLayout>("print.layout", { doc: tab.id, settings }).then(
        (l) => live && (setLayout(l), setProblem(l.sides ? null : "No pages match these settings."), setSide((s) => Math.min(s, Math.max(0, l.sides - 1)))),
        (e) => live && (setLayout(null), setProblem(e.message)),
      )
    }, 80)
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [settings, loaded, caps, range.ok, tab.id])

  const print = async () => {
    let output: string | null = null
    if (pdf) {
      output = await host.pickSave({ title: "Save as PDF", name: tab.doc.name.replace(/(\.pdf)?$/i, " (print).pdf"), filters: PDF })
      if (!output) return
    }
    const { copies: _, ...remember } = o
    void call("settings.set", { print: remember }).catch(() => {})
    close()
    const r = await runJob<{ sides: number; pictures: boolean }>(pdf ? "Saving" : "Printing", "print.run", { doc: tab.id, settings: { ...settings, output } })
    const changed = settings.color === "gray" || settings.save_ink !== "off"
    if (r && pdf && r.pictures && changed && settings.color !== "mono") toast.warning("Saved as PDF", { description: "Some colors here can only be changed in pictures, so the text cannot be selected." })
    else if (r) toast.success(pdf ? "Saved as PDF" : `Sent ${plural(r.sides, "page")} to the printer`)
  }
  const blocked = tab.doc.security && !tab.doc.security.print
  const paper = own ? undefined : caps?.papers.find((p) => p.id === o.paper)
  return (
    <Modal title="Print" width={912} flush action={pdf ? "Save as PDF" : "Print"} onAction={print} disabled={!!blocked || !range.ok || !!problem || !layout || !o.printer}
      extra={<span className="text-muted-foreground truncate text-xs/relaxed" aria-live="polite">
        {blocked ? "The author of this document does not allow printing." : !range.ok ? "This page range is not possible." : problem ?? (layout ? `${plural(layout.sheets * o.copies, "sheet")}${paper ? ` of ${paper.name}` : ""}` : "")}
      </span>}>
      <div className="grid h-[min(620px,calc(100vh-10rem))] relative grid-cols-2 border-y before:absolute before:inset-y-0 before:left-1/2 before:z-10 before:w-(--hair) before:bg-border">
        <ScrollArea>
          <Section>
            <Row label="Printer">
              <Choice label="Printer" value={o.printer} onChange={(printer) => patch({ printer, own_size: null })} options={printers.map((p) => [p.id, p.name] as const)} />
              {!pdf && host.kind === "app" && <IconButton icon={Settings2} label="Printer's own settings" className="shrink-0" onClick={() => void attempt(() => call("print.properties", { printer: o.printer }))} />}
            </Row>
            {!pdf && (
              <>
                <Row label="Copies"><NumberInput label="Copies" min={1} max={Math.max(1, caps?.max_copies ?? 999)} value={o.copies} onChange={(copies) => patch({ copies: Math.round(copies) })} /></Row>
                {o.copies > 1 && <Row label=""><Check label="Collate" checked={o.collate} onChange={(collate) => patch({ collate })} /></Row>}
              </>
            )}
            <Row label="Paper">
              <Choice label="Paper" value={own ? "own" : (o.paper ?? "")} onChange={(paper) => patch(paper === "own" ? { own_size: true } : { paper, own_size: false })}
                options={[...(o.type === "size" ? [["own" as string | number, "Same as document"] as const] : []), ...(caps?.papers ?? []).map((p) => [p.id, p.name] as const)]} />
            </Row>
            {o.type === "size" && (
              <>
                <Row label="Scaling"><Choice label="Scaling" value={o.mode} onChange={(mode) => patch({ mode })} options={[["shrink", "Shrink large pages"], ["fit", "Fit to paper"], ["fill", "Fill paper, crop edges"], ["actual", "Actual size"], ["custom", "Custom scale"]]} /></Row>
                {o.mode === "custom" && <Row label="Scale"><NumberInput label="Scale" unit="%" min={1} max={1000} value={o.scale} onChange={(scale) => patch({ scale })} /></Row>}
              </>
            )}
            {!!caps?.bins.length && <Row label="Tray"><Choice label="Tray" value={o.bin ?? "auto"} onChange={(b) => patch({ bin: b === "auto" ? null : b })} options={[["auto" as string | number, "Automatic"], ...caps.bins.map((b) => [b.id, b.name] as const)]} /></Row>}
            {!own && <Row label="Orientation"><Choice label="Orientation" value={o.orientation} onChange={(orientation) => patch({ orientation })} options={[["auto", "Automatic"], ["portrait", "Portrait"], ["landscape", "Landscape"]]} /></Row>}
            {caps?.duplex && o.type !== "booklet" && (
              <Row label="Both sides"><Choice label="Both sides" value={o.duplex} onChange={(duplex) => patch({ duplex })} options={[["off", "Off"], ["long", "Flip on long edge"], ["short", "Flip on short edge"]]} /></Row>
            )}
          </Section>
          <Section title="Ink">
            <Row label="Color"><Choice label="Color" value={o.color} onChange={(color) => patch({ color })} options={[...(caps?.color === false ? [] : [["color", "Color"] as const]), ["gray", "Grayscale"], ["mono", "Black and white"]]} /></Row>
            <Row label="Save ink"><Choice label="Save ink" value={o.save_ink} onChange={(save_ink) => patch({ save_ink })} options={[["off", "Off"], ["low", "A little"], ["medium", "Medium"], ["high", "As much as possible"]]} /></Row>
            {o.save_ink !== "off" && <Row label=""><Check label="Keep text dark" checked={o.keep_text_dark} onChange={(keep_text_dark) => patch({ keep_text_dark })} /></Row>}
            {pdf && o.color === "mono" && <FieldDescription>Black and white is made of dots, so pages are saved as pictures and their text cannot be selected.</FieldDescription>}
          </Section>
          {tab.doc.page_count > 1 && <Section title="Pages">
            {range.ui}
            <Row label="Include"><Choice label="Include" value={o.subset} onChange={(subset) => patch({ subset })} options={[["all", "Odd and even"], ["odd", "Odd pages only"], ["even", "Even pages only"]]} /></Row>
            <Check label="Last page first" checked={o.reverse} onChange={(reverse) => patch({ reverse })} />
          </Section>}
          <Section title="Layout">
            <Tabs value={o.type} onValueChange={(t) => patch({ type: t as LayoutType })}>
              <TabsList className="grid w-full grid-cols-4">
                <TabsTrigger value="size">Single</TabsTrigger><TabsTrigger value="multiple">Multiple</TabsTrigger><TabsTrigger value="booklet">Booklet</TabsTrigger><TabsTrigger value="poster">Poster</TabsTrigger>
              </TabsList>
              <TabsContent value="multiple" className="grid gap-3 pt-3">
                <Row label="Pages per sheet">
                  <Choice label="Pages per sheet" value={[1, 2, 4, 6, 9, 16].includes(o.cols * o.rows) ? `${o.cols}x${o.rows}` : "custom"} onChange={(v) => v !== "custom" && patch({ cols: +v.split("x")[0], rows: +v.split("x")[1], either_way: true })}
                    options={[...new Map([["2x1", "2"], ["2x2", "4"], ["3x2", "6"], ["3x3", "9"], ["4x4", "16"], [`${o.cols}x${o.rows}`, `${o.cols * o.rows}`], ...([1, 2, 4, 6, 9, 16].includes(o.cols * o.rows) ? [] : [["custom", `${o.cols * o.rows}`]])] as [string, string][])]} />
                </Row>
                <Row label="Across, down">
                  <NumberInput label="Across" min={1} max={10} value={o.cols} onChange={(cols) => patch({ cols: Math.round(cols), either_way: false })} />
                  <NumberInput label="Down" min={1} max={10} value={o.rows} onChange={(rows) => patch({ rows: Math.round(rows), either_way: false })} />
                </Row>
                <Row label="Order"><Choice label="Page order" value={o.order} onChange={(order) => patch({ order })} options={[["horizontal", "Across, then down"], ["horizontal_reversed", "Across, right to left"], ["vertical", "Down, then across"], ["vertical_reversed", "Down, right to left"]]} /></Row>
                <Row label="Space between"><NumberInput label="Space between pages" unit="pt" min={0} max={144} value={o.gap} onChange={(gap) => patch({ gap })} /></Row>
                <Check label="Draw a border around each page" checked={o.border} onChange={(border) => patch({ border })} />
              </TabsContent>
              <TabsContent value="booklet" className="grid gap-3 pt-3">
                <Row label="Binding"><Choice label="Binding" value={o.binding} onChange={(binding) => patch({ binding })} options={[["left", "Left"], ["right", "Right"], ["left_tall", "Left, tall"], ["right_tall", "Right, tall"]]} /></Row>
                <Row label="Sides"><Choice label="Sides" value={o.booklet} onChange={(booklet) => patch({ booklet })} options={[["both", "Both sides"], ["front", "Front sides only"], ["back", "Back sides only"]]} /></Row>
                {caps && !caps.duplex && <p className="text-muted-foreground text-xs text-pretty">This printer cannot print both sides by itself. Print the front sides, put the stack back in, then print the back sides.</p>}
              </TabsContent>
              <TabsContent value="poster" className="grid gap-3 pt-3">
                <Row label="Scale"><NumberInput label="Poster scale" unit="%" min={1} max={2000} step={10} value={o.poster_scale} onChange={(poster_scale) => patch({ poster_scale })} /></Row>
                <Row label="Overlap"><NumberInput label="Overlap" unit="pt" min={0} max={144} value={o.overlap} onChange={(overlap) => patch({ overlap })} /></Row>
                <Check label="Cut marks" checked={o.cut_marks} onChange={(cut_marks) => patch({ cut_marks })} />
                <Check label="Label each sheet" checked={o.labels} onChange={(labels) => patch({ labels })} />
                <Check label="Tile only pages larger than the paper" checked={o.only_large} onChange={(only_large) => patch({ only_large })} />
              </TabsContent>
            </Tabs>
            <Check label="Turn pages to match the paper" checked={o.auto_rotate} onChange={(auto_rotate) => patch({ auto_rotate })} />
            <Check label="Center on the paper" checked={o.center} onChange={(center) => patch({ center })} />
          </Section>
          <Section title="Content">
            <Row label="Print"><Choice label="What to print" value={o.content} onChange={(content) => patch({ content })} options={[["markups", "Document and comments"], ["document", "Document only"], ["stamps", "Document and stamps"], ["forms_only", "Form answers only"]]} /></Row>
            <Row label="Quality"><Choice label="Quality" value={o.dpi} onChange={(dpi) => patch({ dpi })} options={[...new Set([150, 300, 600, o.dpi, ...(caps?.dpis ?? []).filter((d) => d <= 1200)])].sort((a, b) => a - b).map((d) => [d, `${d} dpi`] as const)} /></Row>
          </Section>
        </ScrollArea>
        <Preview tab={tab} settings={settings} side={side} sides={layout?.sides ?? 0} setSide={setSide} ready={!!layout && !problem && range.ok} scale={layout?.scale ?? null} />
      </div>
    </Modal>
  )
}

/** Drawn by the print engine itself, so what shows here is what comes out. */
function Preview({ tab, settings, side, sides, setSide, ready, scale }: { tab: Tab; settings: unknown; side: number; sides: number; setSide: (n: number) => void; ready: boolean; scale: number | null }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    if (!ready) return
    let live = true
    const slow = setTimeout(() => setBusy(true), 250)
    const done = () => {
      clearTimeout(slow)
      if (live) setBusy(false)
    }
    const timer = setTimeout(() => {
      host.bytes("print.preview", { doc: tab.id, settings, side, width: 760 }).then((buf) => {
        const c = ref.current
        if (!live || !c) return
        const [w, h] = new Uint32Array(buf, 0, 2)
        c.width = w
        c.height = h
        c.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(buf, 8), w, h), 0, 0)
        c.style.visibility = "visible"
      }, () => {}).finally(done)
    }, 60)
    return () => {
      live = false
      clearTimeout(timer)
      clearTimeout(slow)
    }
  }, [tab.id, settings, side, ready])
  return (
    <div className="bg-desk flex min-h-0 flex-col">
      <div className="relative min-h-0 flex-1" data-preview>
        <canvas ref={ref} aria-label="Print preview" className="absolute inset-0 m-auto max-h-[calc(100%-2.5rem)] max-w-[calc(100%-3rem)] bg-white shadow-[0_0_0_1px_var(--page-edge),0_8px_24px_-12px_rgb(0_0_0/.35)]" style={{ visibility: "hidden", opacity: busy ? 0.4 : 1 }} />
        {busy && <Spinner className="absolute inset-0 m-auto size-5" />}
      </div>
      <div className="centre-line h-11 shrink-0 px-4 [--mid:152px] text-xs/relaxed">
        <span className="text-muted-foreground">{scale ? `${Math.round(scale)}%` : ""}</span>
        <div className="flex items-center gap-2">
          <Button type="button" variant="ghost" size="icon" aria-label="Previous side" disabled={!side} onClick={() => setSide(side - 1)}><ChevronLeft /></Button>
          <span className="w-20 text-center">{sides ? `${side + 1} of ${sides}` : "Nothing"}</span>
          <Button type="button" variant="ghost" size="icon" aria-label="Next side" disabled={side + 1 >= sides} onClick={() => setSide(side + 1)}><ChevronRight /></Button>
        </div>
        <span />
      </div>
    </div>
  )
}
