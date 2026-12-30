import { openDialog } from "@/lib/actions"
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { addAnnots, attempt, change, confirm } from "@/lib/docs"
import { boundsOf, normRect, quadOf, type PageTransform } from "@/lib/geometry"
import { call, host } from "@/lib/host"
import { drawPicture } from "@/lib/pixels"
import { showPanel } from "@/lib/sides"
import { get, patchTab, set, styleFor, tabById, useStore, type Style, type Tab, type Tool } from "@/lib/store"
import { redactLook } from "@/panels/redaction"
import type { NewAnnot, PageText, Point, Rect } from "@/lib/types"
import { endEditing, markSelection, viewer, zoomStep } from "./api"
import { clamp } from "@/lib/utils"
import { counting, subjectOf } from "@/lib/counts"
import { writeDate } from "@/lib/dates"
import { boxCenter, boxShape, placeAt, signatureRect, textStart, TYPED_PADDING } from "./placing"
import { SelectionMenu } from "./selection-menu"
import { cloudPath } from "./shapes"
import { SnapMark, snapped, useMeasured, type Snapped } from "./snapping"
import { charAt, lineAt, ordered, wordAt } from "./text"

const MARKUP: Tool[] = ["highlight", "underline", "squiggly", "strikeout", "replace", "redact"]
const BOXES: Tool[] = [
  "square", "circle", "cloud", "textbox", "redact", "blur", "pixelate", "blackout", "whiteout", "link", "snapshot", "zoom", "crop",
  "signature-field", "add-image", "stamp", "signature", "initials", "field-text", "field-checkbox", "field-radio", "field-combo",
  "field-list", "field-button", "field-signature",
]
const LINES: Tool[] = ["line", "arrow", "distance", "callout", "calibrate"]
const POLYS: Tool[] = ["polygon", "polyline", "perimeter", "area", "angle"]
const MEASURES: Tool[] = ["distance", "perimeter", "area", "angle", "calibrate"]
/** Shapes that take the size of a printed box. */
const FRAMES: Tool[] = ["square", "circle", "cloud", "textbox"]
const CLICKS: Tool[] = ["note", "file", "caret", "typewriter", "add-text", "check", "cross", "dot", "date", "detail", "count"]

const CLICK_SIZE: Partial<Record<Tool, [number, number]>> = {
  stamp: [150, 48], signature: [150, 50], initials: [60, 36], textbox: [160, 60], "field-text": [160, 22], "field-checkbox": [16, 16],
  "field-radio": [16, 16], "field-combo": [140, 22], "field-list": [140, 60], "field-button": [100, 26], "field-signature": [180, 50],
  "signature-field": [180, 60], "add-image": [200, 150],
}

export const ToolLayer = memo(function ToolLayer({ tab, page, t, text, focused, shown }: { focused: boolean; shown: number; tab: Tab; page: number; t: PageTransform; text: PageText | null }) {
  const tool = useStore((s) => s.tool)
  const prefs = useStore((s) => s.prefs)
  const layer = useRef<HTMLDivElement>(null)
  const [draft, showDraft] = useState<Point[]>([])
  const drawn = useRef(draft)
  const setDraft = (d: Point[]) => showDraft((drawn.current = d))
  const [sent, setSent] = useState<Sent[]>([])
  useEffect(() => setSent((l) => (l.some((x) => onPage(x, shown)) ? l.filter((x) => !onPage(x, shown)) : l)), [shown])
  const [hover, setHover] = useState<Point | null>(null)
  const [mark, setMark] = useState<Snapped | null>(null)
  const asked = useRef(0)
  const exact = useRef<Promise<Point | null>[]>([])
  const mode = useRef<"text" | "box" | "line" | "ink" | "erase" | null>(null)
  const origin = useRef<Point>([0, 0])
  const pulling = useRef(0)
  const latest = useRef((_x: number, _y: number) => {})
  useEffect(() => () => {
    clearInterval(pulling.current)
    pageHooks.delete(page)
  }, [page])
  const clicks = useRef({ time: 0, count: 0, at: [0, 0] as Point })
  const style = styleFor(prefs, tool)

  useEffect(() => {
    mode.current = null
    layer.current?.removeAttribute("data-away")
    setDraft([])
    setHover(null)
    setMark(null)
  }, [tool])
  const seen = useRef(t)
  useLayoutEffect(() => {
    const old = seen.current
    seen.current = t
    if (old.scale === t.scale && old.rot === t.rot) return
    const keep = (p: Point) => t.toScreen(old.toUser(p))
    asked.current++
    origin.current = keep(origin.current)
    if (drawn.current.length) setDraft(drawn.current.map(keep))
    setHover(null)
    setMark(null)
  }, [t])
  useEffect(() => {
    if (!POLYS.includes(tool) || !draft.length) return
    const key = (e: KeyboardEvent) => {
      if (e.key === "Enter") void finishPoly()
      if (e.key === "Escape") setDraft([])
      if (e.key === "Backspace") {
        setDraft(drawn.current.slice(0, -1))
        exact.current.splice(drawn.current.length)
      }
    }
    addEventListener("keydown", key, true)
    return () => removeEventListener("keydown", key, true)
  })

  if (tool === "hand" || tool === "edit-content") return null

  const at = (e: { clientX: number; clientY: number }): Point => {
    const r = layer.current!.getBoundingClientRect()
    return [e.clientX - r.left, e.clientY - r.top]
  }
  const charUnder = (clientX: number, clientY: number): [number, number] | null => {
    const el = document.elementsFromPoint(clientX, clientY).find((n) => n.closest?.("[data-page]"))?.closest<HTMLElement>("[data-page]")
    const mine = el?.closest("[data-testid=viewer]") === layer.current?.closest("[data-testid=viewer]")
    const p = el && mine ? Number(el.dataset.page) : page
    if (p !== page) {
      const hook = pageHooks.get(p)
      return hook ? hook(clientX, clientY) : null
    }
    return here(clientX, clientY)
  }
  const here = (clientX: number, clientY: number): [number, number] | null => {
    if (!text) return null
    const u = t.toUser(at({ clientX, clientY }))
    const c = charAt(text, u)
    if (!c) return null
    const i = c.index * 4
    const b = t.box([text.boxes[i], text.boxes[i + 1], text.boxes[i + 2], text.boxes[i + 3]])
    const [x] = at({ clientX, clientY })
    return [page, c.index + (x > b.left + b.width / 2 ? 1 : 0)]
  }
  if (focused) pageHooks.set(page, here)

  const inside = ([x, y]: Point): Point => [clamp(x, 0, t.width), clamp(y, 0, t.height)]
  const fitted = (a: Point, b: Point): [Point, Point] => {
    const shift = (lo: number, hi: number, full: number) => (lo < 0 ? -lo : hi > full ? Math.max(full - hi, -lo) : 0)
    const dx = shift(Math.min(a[0], b[0]), Math.max(a[0], b[0]), t.width)
    const dy = shift(Math.min(a[1], b[1]), Math.max(a[1], b[1]), t.height)
    return [inside([a[0] + dx, a[1] + dy]), inside([b[0] + dx, b[1] + dy])]
  }

  const extend = (x: number, y: number) => {
    const f = charUnder(x, y)
    const sel = get().tabs.find((o) => o.id === tab.id)?.selection
    if (f && sel && (f[0] !== sel.focus[0] || f[1] !== sel.focus[1])) patchTab(tab.id, { selection: { ...sel, focus: f } })
  }
  latest.current = extend
  const pull = (x: number, y: number) => {
    const r = layer.current!.closest("[data-testid=viewer]")!.getBoundingClientRect()
    const by = y < r.top + 16 ? y - r.top - 16 : y > r.bottom - 16 ? y - r.bottom + 16 : 0
    clearInterval(pulling.current)
    if (by)
      pulling.current = window.setInterval(() => {
        viewer()?.scrollBy(0, clamp(by / 2, -30, 30))
        latest.current(x, clamp(y, r.top + 2, r.bottom - 2))
      }, 16)
  }

  const finished = () => {
    if (!get().prefs.sticky && get().tool === tool) set({ tool: "select" })
  }
  const send = async (shape: Point[], work: () => Promise<unknown>) => {
    const mine = { id: ++sends, tool, draft: shape, style }
    setDraft([])
    setSent((l) => [...l, mine])
    try {
      await attempt(work)
    } finally {
      const until = tabById(tab.id)?.doc.revision ?? 0
      setSent((l) => l.map((x) => (x === mine ? { ...x, until } : x)))
    }
  }

  const measuring = MEASURES.includes(tool)
  const exacting = measuring || tool === "line" || tool === "arrow"
  const snaps = measuring ? prefs.snap : prefs.snap_fill
  const follow = (p: Point, e: React.PointerEvent) => {
    const turn = ++asked.current
    if (e.shiftKey) return setMark(null)
    void snapped(snaps, tab.id, page, t, p, e).then((s) => {
      if (turn !== asked.current) return
      setMark(s)
      if (!s) return
      if (POLYS.includes(tool)) setHover(s.at)
      else if (mode.current === "line") setDraft([drawn.current[0], s.at])
    })
  }
  const settle = (index: number, e: React.PointerEvent) => {
    if (!exacting || e.shiftKey) return
    const list = exact.current
    const place = snapped(snaps, tab.id, page, t, drawn.current[index], e).then((s) => {
      const at = s && t.toUser(s.at)
      if (at && exact.current === list && list[index] === place && drawn.current[index]) {
        const to = seen.current.toScreen(at)
        if (!index) origin.current = to
        setDraft(drawn.current.map((q, i) => (i === index ? to : q)))
      }
      return at
    })
    list[index] = place
  }
  const taken = (d: Point[]) => {
    const [points, places] = [d.map((p) => t.toUser(p)), exact.current]
    exact.current = []
    return async () => (await Promise.all(places)).reduce((all, at, i) => (at && i < all.length ? all.with(i, at) : all), points)
  }

  const closing = (p: Point) => drawn.current.length > 2 && Math.hypot(p[0] - drawn.current[0][0], p[1] - drawn.current[0][1]) <= CLOSE

  const down = (e: React.PointerEvent) => {
    if (e.button !== 0) return
    const p = at(e)
    if (get().editing) return endEditing()
    viewer()?.focus()
    if (tab.selected.length) patchTab(tab.id, { selected: [] })
    layer.current!.setPointerCapture(e.pointerId)

    if (tool === "select" || MARKUP.includes(tool)) {
      const near = text && charAt(text, t.toUser(p))
      const onText = near && near.distance < (tool === "select" ? 40 : 4)
      if (onText || tool === "select") {
        mode.current = "text"
        const c = clicks.current
        const same = performance.now() - c.time < 400 && Math.hypot(p[0] - c.at[0], p[1] - c.at[1]) < 6
        clicks.current = { time: performance.now(), count: same ? c.count + 1 : 1, at: p }
        if (near && onText && clicks.current.count > 1) {
          const [a, b] = clicks.current.count === 2 ? wordAt(text!, near.index) : lineAt(text!, near.index)
          return patchTab(tab.id, { selection: { anchor: [page, a], focus: [page, b] } })
        }
        const pos = onText ? here(e.clientX, e.clientY) : null
        if (pos && e.shiftKey && tab.selection) return patchTab(tab.id, { selection: { ...tab.selection, focus: pos } })
        return patchTab(tab.id, { selection: pos ? { anchor: pos, focus: pos } : null })
      }
    }
    if (!drawn.current.length || !POLYS.includes(tool)) exact.current = []
    if (POLYS.includes(tool)) {
      const last = drawn.current.at(-1)
      if (closing(p)) {
        if (tool === "polyline" || tool === "perimeter") {
          exact.current[drawn.current.length] = exact.current[0]
          setDraft([...drawn.current, drawn.current[0]])
        }
        return void finishPoly()
      }
      if (last && Math.hypot(p[0] - last[0], p[1] - last[1]) <= 3) return
      setDraft([...drawn.current, e.shiftKey && last ? snap(last, p) : p])
      settle(drawn.current.length - 1, e)
      return void (tool === "angle" && drawn.current.length === 3 && finishPoly())
    }
    if (CLICKS.includes(tool)) return void click(p, e.altKey)
    if (tool === "ink" || tool === "eraser") mode.current = tool === "ink" ? "ink" : "erase"
    else if (LINES.includes(tool)) mode.current = "line"
    else if (BOXES.includes(tool) || tool === "highlight") mode.current = "box"
    origin.current = p
    setDraft([p, p])
    if (mode.current === "line") settle(0, e)
  }

  const move = (e: React.PointerEvent) => {
    const p = at(e)
    if (exacting) follow(p, e)
    if (POLYS.includes(tool)) return setHover(closing(p) ? draft[0] : e.shiftKey && draft.length ? snap(draft[draft.length - 1], p) : p)
    if (tool === "eraser") setHover(p)
    if (!mode.current) return
    if (mode.current === "text") {
      if (!(e.buttons & 1) || clicks.current.count > 1) return
      extend(e.clientX, e.clientY)
      return pull(e.clientX, e.clientY)
    }
    layer.current!.toggleAttribute("data-away", p[0] < 0 || p[1] < 0 || p[0] > t.width || p[1] > t.height)
    if (mode.current === "ink" || mode.current === "erase") {
      const more = e.nativeEvent.getCoalescedEvents?.().map(at) ?? []
      return setDraft([...drawn.current, ...(more.length ? more : [p]).map(inside)])
    }
    const from = origin.current
    setDraft([from, inside(e.shiftKey ? (mode.current === "line" ? snap(from, p) : square(from, p)) : p)])
  }

  const up = async (e: React.PointerEvent) => {
    const m = mode.current
    if (m === "text") clicks.current.count === 1 && extend(e.clientX, e.clientY)
    else if (m) move(e)
    mode.current = null
    layer.current?.removeAttribute("data-away")
    clearInterval(pulling.current)
    if (!m) return
    if (m === "line" && exacting && drawn.current[1]) {
      settle(1, e)
      asked.current++
      setMark(null)
    }
    const d = drawn.current
    if (m === "text") {
      const sel = get().tabs.find((x) => x.id === tab.id)?.selection
      if (sel) {
        const [a, b] = ordered(sel)
        if (a[0] === b[0] && a[1] === b[1]) return patchTab(tab.id, { selection: null })
      }
      if (sel && tool !== "select") {
        await markSelection(tool as NewAnnot["kind"])
      }
      return
    }
    if (!d[1]) return setDraft([])
    if (m === "ink") return send(d, () => addAnnots([ink(d, t, style, page)]))
    if (m === "erase") return send([], () => change("annot.erase", { page, points: d.map((q) => t.toUser(q)), radius: ERASER / t.scale }))
    const [a, b] = d
    const small = Math.hypot(b[0] - a[0], b[1] - a[1]) < 5
    if (m === "line") return small ? setDraft([]) : send(d, () => line(a, b))
    let [from, end] = [a, b]
    if (small) {
      const size = CLICK_SIZE[tool]
      if (tool === "zoom") zoomStep(1)
      if (!size && !FRAMES.includes(tool)) return setDraft([])
      const aspect = get().pending?.aspect
      const [w, h] = (size ?? [0, 0]).map((v) => v * t.scale)
      ;[from, end] = fitted(a, [a[0] + w, a[1] + (aspect ? w / aspect : h)])
    }
    await send([from, end], () => placeBox(normScreen(from, end), t.userRect(from, end), small ? t.toUser(a) : null, e.altKey))
  }

  const look = {
    color: style.color, fill: style.fill, opacity: style.opacity, width: style.width, dash: style.dash,
  }
  const textLook = { font: style.font, font_size: style.font_size, text_color: style.text_color, align: style.align }

  async function line(a: Point, b: Point) {
    const places = taken([a, b])
    finished()
    const points = await places()
    if (String(points[0]) === String(points[1])) return
    if (tool === "calibrate") {
      return void openDialog({ kind: "calibrate", length: Math.hypot(points[1][0] - points[0][0], points[1][1] - points[0][1]) * t.geo.unit })
    }
    if (tool === "callout") {
      const right = b[0] >= a[0]
      const [w, h] = [150 * t.scale, 44 * t.scale]
      const box: [Point, Point] = right ? [[b[0], b[1] - h / 2], [b[0] + w, b[1] + h / 2]] : [[b[0] - w, b[1] - h / 2], [b[0], b[1] + h / 2]]
      const made = await addAnnots([{ page, kind: "callout", ...look, ...textLook, points, rect: t.userRect(...fitted(...box)), contents: "" }], true)
      if (made?.[0]) set({ editing: { page, annot: made[0].id } })
    } else
      await addAnnots([{
        page, kind: tool as NewAnnot["kind"], ...look, points, line_ends: style.line_ends, rect: boundsOf(points, style.width * 4),
        ...(tool === "distance" && { measure: prefs.measure }),
      }], !get().prefs.sticky)
  }

  async function finishPoly() {
    const d = drawn.current
    const places = taken(d)
    setDraft([])
    const closed = tool === "polygon" || tool === "area"
    const corners = closed || tool === "angle" ? 3 : 2
    if (d.length < corners) return
    finished()
    await send(closed ? [...d, d[0]] : d, async () => {
      const points = await places()
      await addAnnots([{
        page, kind: tool as NewAnnot["kind"], ...look, points, line_ends: style.line_ends, rect: boundsOf(points, style.width * 2),
        ...(tool !== "polygon" && tool !== "polyline" && { measure: prefs.measure }),
      }], !get().prefs.sticky)
    })
  }

  async function click(p: Point, free: boolean) {
    const u = t.toUser(p)
    const around = (w: number, h: number): Rect => t.userRect(...fitted([p[0] - (w * t.scale) / 2, p[1] - (h * t.scale) / 2], [p[0] + (w * t.scale) / 2, p[1] + (h * t.scale) / 2]))
    if (tool === "typewriter" || tool === "add-text") {
      const top: Point = [p[0], p[1] - (style.font_size * t.scale) / 2]
      const editing = { page, at: t.toUser(top) }
      set({ editing })
      const place = free ? null : await placeAt(tab, page, u, style)
      if (get().editing === editing && (place?.inside || place?.line)) set({ editing: { page, at: textStart(place, t, u, style, tool === "typewriter" ? TYPED_PADDING : 0) } })
      return
    }
    if (tool === "count") {
      const { name, color } = counting()
      const { width, height } = tab.geometry[page]
      const r = Math.max(5, Math.min(width, height) / 120) * t.scale
      return void (await addAnnots([{ page, kind: "circle", rect: t.userRect([p[0] - r, p[1] - r], [p[0] + r, p[1] + r]), color, fill: color, width: 0, opacity: 0.75, subject: subjectOf(name) }]))
    }
    if (tool === "note") {
      await addAnnots([{ page, kind: "note", rect: normRect(u, [u[0] + 20, u[1] - 20]), color: style.color, icon: "Comment", contents: "" }], true)
      showPanel("comments")
    } else if (tool === "file") {
      const [file] = await host.pickOpen({ title: "Attach a File" })
      if (file) await addAnnots([{ page, kind: "file", rect: normRect(u, [u[0] + 20, u[1] - 20]), color: style.color, icon: "PushPin", file_path: file }], true)
    } else if (tool === "caret") await addAnnots([{ page, kind: "caret", rect: around(10, 12), color: style.color, contents: "" }], true)
    else if (tool === "date" || tool === "detail") {
      const place = free ? null : await placeAt(tab, page, u, style)
      const [x, y] = place?.inside || place?.line ? textStart(place, t, u, style, TYPED_PADDING) : t.toUser([p[0], p[1] - style.font_size * t.scale * 0.6])
      await addAnnots([{ page, kind: "typewriter", rect: [x, y, x, y], width: 0, color: null, ...textLook, ...(tool === "date" ? { contents: writeDate(get().date ?? new Date(), prefs.date_format), subject: "Date" } : { contents: get().detail }) }], true)
    } else {
      const box = free ? null : boxCenter(await placeAt(tab, page, u, style), t, style.font_size)
      const s = style.font_size * (box?.fit ?? 1)
      const [x, y] = box?.center ?? p
      const width = s / 7
      const at = (dx: number, dy: number): Point => t.toUser([x + dx * s * t.scale, y + dy * s * t.scale])
      // Both ends of a mark are as far from its middle as each other, so that it is centered exactly.
      const strokes = {
        check: [[at(-0.42, 0.08), at(-0.12, 0.36)], [at(-0.12, 0.36), at(0.42, -0.36)]],
        cross: [[at(-0.35, -0.35), at(0.35, 0.35)], [at(0.35, -0.35), at(-0.35, 0.35)]],
      }[tool as string]
      if (strokes) await addAnnots([{ page, kind: "ink", strokes, rect: boundsOf(strokes.flat(), width / 2), color: style.color, width, opacity: 1, subject: tool === "check" ? "Check Mark" : "Cross Mark" }])
      else await addAnnots([{ page, kind: "circle", rect: t.userRect(...[-1, 1].map((k): Point => [x + k * s * 0.275 * t.scale, y + k * s * 0.275 * t.scale]) as [Point, Point]), color: style.color, fill: style.color, width: 0, opacity: 1, subject: "Dot" }])
      return
    }
    finished()
  }

  async function placeBox(screen: { left: number; top: number; width: number; height: number }, rect: Rect, clicked: Point | null, free: boolean) {
    if (tool === "zoom") return viewer()?.zoomToRect(page, rect)
    if (tool === "snapshot") {
      if (tab.doc.security && !tab.doc.security.copy) toast.error("The author of this document does not allow copying.")
      else await snapshot(tab.id, page, t, tab.view.turns, screen)
      return finished()
    }
    if (tool === "crop") {
      if (await confirm("Crop This Page?", "Cropping hides the area outside the box. It does not delete it, and you can undo or reset it at any time.", "Crop Page"))
        await change("page.crop", { pages: [page], rect })
      return finished()
    }
    if (tool === "blur" || tool === "pixelate" || tool === "blackout" || tool === "whiteout") {
      if (tab.fields?.some((f) => f.signed) && !(await confirm("Change a Signed Document?", "This removes content for good, so the signatures in this document are cleared.", "Change It", true))) return
      await change("redact.effect", { page, rect, effect: tool, strength: Math.round((prefs.styles.blur?.opacity ?? 0.5) * 100) })
      return
    }
    if (tool === "redact") return void (await addAnnots([{ page, kind: "redact", quads: [quadOf(rect, t.geo.rotate)], rect, ...redactLook(prefs) }]))
    if (tool === "link") {
      void openDialog({ kind: "link", page, rect })
      return finished()
    }
    if (tool === "signature-field") {
      set({ dialog: { kind: "sign", page, rect } })
      return finished()
    }
    if (tool.startsWith("field-")) {
      const kind = tool.slice(6)
      const names = new Set([...(get().tabs.find((o) => o.id === tab.id)?.fields?.map((f) => f.name) ?? []), ...(given.get(tab.id) ?? [])])
      const word = { text: "Text", checkbox: "Check", radio: "Group", combo: "Dropdown", list: "List", button: "Button", signature: "Signature" }[kind]
      let n = 1
      while (names.has(`${word}${n}`)) n++
      given.set(tab.id, [...(given.get(tab.id) ?? []), `${word}${n}`])
      finished()
      const made = await change<{ id: string }[]>("form.create", { fields: [{ kind, page, rect, name: `${word}${n}`, ...(["text", "combo", "list"].includes(kind) && { border_color: "#737373", border_width: 1 }), ...(kind === "combo" || kind === "list" ? { options: [{ value: "Option 1", label: "Option 1" }] } : {}) }] })
      if (made?.[0]) patchTab(tab.id, { selected: [`field:${made[0].id}`] })
      given.set(tab.id, given.get(tab.id)!.filter((x) => x !== `${word}${n}`))
      return
    }
    const pending = get().pending
    if (tool === "add-image") {
      if (pending?.image_path) await change("content.add_image", { page, rect: contain(rect, pending.aspect), path: pending.image_path })
      set({ pending: null })
      return finished()
    }
    if (tool === "stamp" || tool === "signature" || tool === "initials") {
      if (!pending) return void toast.info("Choose a stamp or signature first.")
      const { aspect, ...what } = pending
      finished()
      const place = clicked && !free && tool !== "stamp" ? await placeAt(tab, page, clicked, style) : null
      const fits = clicked && (place?.inside || place?.line) ? signatureRect(place, t, clicked, aspect ? [CLICK_SIZE[tool]![0], CLICK_SIZE[tool]![0] / aspect] : CLICK_SIZE[tool]!) : contain(rect, aspect)
      await addAnnots([{ page, kind: "stamp", rect: turned(fits, style.rotation), opacity: style.opacity, rotation: style.rotation, ...(!what.stamp && { color: style.color }), ...what, ...(tool !== "stamp" && { subject: tool === "signature" ? "Signature" : "Initials" }) }], true)
      return
    }
    if (tool === "highlight") return void (await addAnnots([{ page, kind: "highlight", quads: [quadOf(rect, t.geo.rotate)], rect, color: style.color, opacity: style.opacity }]))
    if (FRAMES.includes(tool) && !free) rect = boxShape(await placeAt(tab, page, clicked ?? [(rect[0] + rect[2]) / 2, (rect[1] + rect[3]) / 2], style), rect, !!clicked)
    if (rect[0] === rect[2]) return
    const extra = tool === "cloud" ? { points: [[rect[0], rect[3]], [rect[2], rect[3]], [rect[2], rect[1]], [rect[0], rect[1]]] as Point[] } : tool === "textbox" ? { ...textLook, contents: "" } : {}
    finished()
    const made = await addAnnots([{ page, kind: tool as NewAnnot["kind"], rect, ...look, ...extra }], !get().prefs.sticky || tool === "textbox")
    if (tool === "textbox" && made?.[0]) set({ editing: { page, annot: made[0].id } })
  }

  const selecting = tool === "select" || MARKUP.includes(tool)
  const tip = POLYS.includes(tool) ? hover : tool === "distance" ? (draft[1] ?? null) : null
  return (
    <div
      ref={layer}
      data-testid="tool-layer"
      data-tool={tool}
      className="absolute inset-0 touch-none data-away:cursor-default!"
      style={{ cursor: selecting ? "text" : tool === "eraser" ? "none" : undefined }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={(e) => void up(e)}
      onPointerLeave={() => {
        asked.current++
        setHover(null)
        setMark(null)
      }}
      onPointerCancel={() => {
        mode.current = null
        layer.current?.removeAttribute("data-away")
        clearInterval(pulling.current)
        setDraft([])
      }}
      onDoubleClick={() => POLYS.includes(tool) && void finishPoly()}
    >
      {sent.filter((x) => !onPage(x, shown)).map((x) => <Preview key={x.id} tool={x.tool} draft={x.draft} hover={null} style={x.style} scale={t.scale} />)}
      <Preview tool={tool} draft={draft} hover={hover} style={style} scale={t.scale} />
      {mark && <SnapMark mark={mark} />}
      {tip && draft.length > 0 && <Tip tool={tool} draft={draft} at={tip} t={t} measure={prefs.measure} />}
      {tool === "select" && focused && <SelectionMenu tab={tab} page={page} t={t} text={text} />}
    </div>
  )
})

interface Sent {
  id: number
  tool: Tool
  draft: Point[]
  style: Style
  until?: number
}
const onPage = (x: Sent, shown: number) => x.until != null && shown >= x.until
let sends = 0
const given = new Map<number, string[]>()
const ERASER = 9
const CLOSE = 10
const pageHooks = new Map<number, (x: number, y: number) => [number, number] | null>()

const normScreen = (a: Point, b: Point) => ({
  left: Math.min(a[0], b[0]), top: Math.min(a[1], b[1]), width: Math.abs(a[0] - b[0]), height: Math.abs(a[1] - b[1]),
})
const square = (a: Point, b: Point): Point => {
  const s = Math.max(Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1]))
  return [a[0] + s * Math.sign(b[0] - a[0] || 1), a[1] + s * Math.sign(b[1] - a[1] || 1)]
}
const snap = (a: Point, b: Point): Point => {
  const step = Math.PI / 4
  const ang = Math.round(Math.atan2(b[1] - a[1], b[0] - a[0]) / step) * step
  const len = Math.hypot(b[0] - a[0], b[1] - a[1])
  return [a[0] + Math.cos(ang) * len, a[1] + Math.sin(ang) * len]
}
export function contain(r: Rect, aspect?: number): Rect {
  if (!aspect) return r
  const [w, h] = [r[2] - r[0], r[3] - r[1]]
  const [nw, nh] = w / h > aspect ? [h * aspect, h] : [w, w / aspect]
  const [cx, cy] = [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]
  return [cx - nw / 2, cy - nh / 2, cx + nw / 2, cy + nh / 2]
}
function turned(r: Rect, degrees: number): Rect {
  const [w, h, a] = [r[2] - r[0], r[3] - r[1], (degrees * Math.PI) / 180]
  const [dx, dy] = [(w * Math.abs(Math.cos(a)) + h * Math.abs(Math.sin(a)) - w) / 2, (w * Math.abs(Math.sin(a)) + h * Math.abs(Math.cos(a)) - h) / 2]
  return [r[0] - dx, r[1] - dy, r[2] + dx, r[3] + dy]
}
function ink(d: Point[], t: PageTransform, style: Style, page: number): NewAnnot {
  const kept = d.filter((p, i) => {
    if (!i || i === d.length - 1) return true
    const q = d[i - 1]
    return Math.hypot(p[0] - q[0], p[1] - q[1]) > 1.5
  })
  const stroke = kept.map((q) => t.toUser(q))
  return { page, kind: "ink", strokes: [stroke], rect: boundsOf(stroke, style.width), color: style.color, width: style.width, opacity: style.opacity }
}
async function snapshot(doc: number, page: number, t: PageTransform, turns: number, b: { left: number; top: number; width: number; height: number }) {
  await attempt(async () => {
    const k = 3
    const tile = [b.left, b.top, b.width, b.height].map((v) => Math.round(v * k))
    const area = { doc, page, scale: t.scale * k, turns, tile }
    if (get().prefs.private && host.kind === "app") await call("page.copy_quietly", area)
    else {
      const c = new OffscreenCanvas(1, 1)
      drawPicture(c, await host.bytes("page.render", area))
      await navigator.clipboard.write([new ClipboardItem({ "image/png": await c.convertToBlob({ type: "image/png" }) })])
    }
    toast.success("Snapshot copied to the clipboard")
  })
}

function Tip({ tool, draft, at, t, measure }: { tool: Tool; draft: Point[]; at: Point; t: PageTransform; measure: { scale: number; unit: string; precision: number } }) {
  const line = tool === "distance" ? draft : [...draft, at]
  const closed = tool === "area" || tool === "polygon"
  const enough = MEASURES.includes(tool) && line.length > (closed || tool === "angle" ? 2 : 1)
  const value = useMeasured(enough ? tool : null, line.map((p) => t.toUser(p)), measure, t.geo.unit)
  const how = tool === "distance" ? "" : tool === "angle" ? (draft.length < 2 ? "Click the corner" : "Click the other end") : draft.length < (closed ? 3 : 2) ? (closed ? "Click to add corners" : "Click to add points") : closed ? "Click the first corner to finish" : "Double-click to finish"
  const [right, low] = [at[0] > t.width / 2, at[1] > t.height - 56]
  return (
    <div data-testid="tip" className="bg-popover text-popover-foreground pointer-events-none absolute z-10 flex h-7 items-center gap-2 rounded-md border px-2 text-xs whitespace-nowrap shadow-md"
      style={{ ...(right ? { right: Math.round(t.width - at[0]) + 16 } : { left: Math.round(at[0]) + 16 }), top: Math.round(at[1]) + (low ? -44 : 16) }}>
      {value && <span className="font-medium tabular-nums">{value}</span>}
      {how && <span className="text-muted-foreground">{how}</span>}
    </div>
  )
}

function Preview({ tool, draft, hover, style, scale }: { tool: Tool; draft: Point[]; hover: Point | null; style: Style; scale: number }) {
  if (tool === "eraser" && hover)
    return (
      <svg className="pointer-events-none absolute inset-0 size-full">
        <circle cx={hover[0]} cy={hover[1]} r={ERASER} fill="white" fillOpacity={0.7} stroke="#334155" />
      </svg>
    )
  if (!draft.length) return null
  const stroke = {
    stroke: style.color, strokeOpacity: style.opacity, strokeWidth: Math.max(1, style.width * scale), fill: "none",
    strokeDasharray: style.dash === "dashed" ? "8 5" : style.dash === "dotted" ? "2 4" : undefined,
  }
  const d = draft.map((p) => p.join(",")).join(" ")
  let shape
  if (tool === "ink") shape = <polyline points={d} {...stroke} strokeLinecap="round" strokeLinejoin="round" />
  else if (POLYS.includes(tool)) {
    const all = (hover ? [...draft, hover] : draft).map((p) => p.join(",")).join(" ")
    const closed = tool === "polygon" || tool === "area"
    const dots = hover && draft.map((p, i) => <circle key={i} cx={p[0]} cy={p[1]} r={!i && draft.length > 2 ? (hover === p ? 7 : 5) : 3} fill={!i && draft.length > 2 ? "white" : style.color} stroke={style.color} strokeWidth={1.5} />)
    shape = (
      <>
        {closed && <polygon points={all} fill={style.fill ?? "none"} fillOpacity={style.opacity} />}
        {closed && hover && draft.length > 1 && <line x1={hover[0]} y1={hover[1]} x2={draft[0][0]} y2={draft[0][1]} {...stroke} strokeDasharray="4 4" />}
        <polyline points={all} {...stroke} />
        {dots}
      </>
    )
  } else if (!draft[1]) return null
  else if (LINES.includes(tool)) shape = <line x1={draft[0][0]} y1={draft[0][1]} x2={draft[1][0]} y2={draft[1][1]} {...stroke} />
  else {
    const b = normScreen(draft[0], draft[1])
    const fill = { fill: style.fill ?? "none", fillOpacity: style.opacity }
    if (tool === "circle") shape = <ellipse cx={b.left + b.width / 2} cy={b.top + b.height / 2} rx={b.width / 2} ry={b.height / 2} {...stroke} {...fill} />
    else if (tool === "cloud")
      shape = <path d={cloudPath([[b.left, b.top], [b.left + b.width, b.top], [b.left + b.width, b.top + b.height], [b.left, b.top + b.height]])} {...stroke} {...fill} />
    else if (tool === "square") shape = <rect x={b.left} y={b.top} width={b.width} height={b.height} {...stroke} {...fill} />
    else if (tool === "highlight") shape = <rect x={b.left} y={b.top} width={b.width} height={b.height} fill={style.color} fillOpacity={0.45} />
    else if (tool === "blur" || tool === "pixelate")
      return <div data-testid="preview" className="pointer-events-none absolute bg-black/5 backdrop-blur-[5px]" style={b} />
    else if (tool === "redact") shape = <rect x={b.left} y={b.top} width={b.width} height={b.height} fill={style.color} fillOpacity={0.12} stroke={style.color} />
    else if (tool === "blackout" || tool === "whiteout")
      shape = <rect x={b.left} y={b.top} width={b.width} height={b.height} fill={tool === "blackout" ? "#000000" : "#ffffff"} className={tool === "whiteout" ? "stroke-marker" : undefined} strokeDasharray="4 3" />
    else shape = <rect x={b.left} y={b.top} width={b.width} height={b.height} className="fill-marker/15 stroke-marker" strokeDasharray="4 3" />
  }
  return <svg data-testid="preview" className="pointer-events-none absolute inset-0 size-full overflow-visible">{shape}</svg>
}
